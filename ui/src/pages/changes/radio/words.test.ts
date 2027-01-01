import { describe, expect, it } from 'vitest';
import type { ChangeState, ChangeView, TargetResult } from '@/api/types/changes';
import { undoNotices, type Linked } from '../change';
import {
  drill,
  guardRemove,
  labMove,
  masterOnly,
  moveHome,
  NAMES,
  prepare,
  prepareNothing,
  resultOf,
  retune,
  steps,
  survey,
  TOWER_B,
} from '../../../../tests/support/radioChanges';
import {
  airText,
  anythingSent,
  applySentence,
  approveSentence,
  asSentence,
  canUndo,
  channelInFull,
  deviceState,
  hitsText,
  inSeconds,
  kindLabel,
  linkEffect,
  noUndo,
  nowSentence,
  operationWords,
  radioFacts,
  radioNotices,
  radioOutcome,
  radioStep,
  reachSentence,
  sameMac,
  settingSentence,
  stateSentence,
  stopSentence,
  undoQuestion,
  undoSentence,
  whatItDoes,
  type RadioFacts,
} from './words';

function facts(change: ChangeView, names = NAMES): RadioFacts {
  const found = radioFacts(change, change.targets[0]!, names, false);
  if (!found) throw new Error('not a radio change');
  return found;
}

describe('which changes are radio changes', () => {
  it('knows one by what it asks for, before there is a plan', () => {
    const change = retune({ plan: undefined });
    expect(radioStep(change.targets[0]!)).toBe('retune');
    expect(facts(change).interface).toBe('wlan1');
  });

  it('leaves an ordinary change alone, planned or not', () => {
    const target = { device_id: 'd', intent: { type: 'lines' as const, lines: ['interface Gi0/1'] } };
    expect(radioStep(target)).toBeUndefined();
    expect(radioFacts({ options: {} }, target, NAMES, false)).toBeUndefined();
  });

  it('takes the plan’s word over the intent’s, so a plan of a kind never slips past the radio view', () => {
    const change = retune();
    change.targets[0]!.intent = { type: 'lines', lines: [] };
    expect(radioStep(change.targets[0]!)).toBe('retune');
  });
});

describe('the other end', () => {
  it('is named by the inventory where the plan reads it', () => {
    expect(facts(retune()).peer).toMatchObject({ name: 'TOWER-B', deviceId: TOWER_B, read: true });
  });

  it('is its MAC, and not read, where Nocturne does not manage it', () => {
    const { peer } = facts(masterOnly());
    expect(peer.name).toBe('the radio 02:00:5E:10:00:0B');
    expect(peer.read).toBe(false);
  });

  it('is named by the proposer’s word on a move home, and still not read', () => {
    expect(facts(moveHome()).peer).toMatchObject({ name: 'TOWER-B', read: false });
  });

  it('is not named after a device the proposer calls it when the MAC is another one', () => {
    const change = moveHome({ radio: { ends: [{ device_id: TOWER_B, mac: '02:00:5E:10:00:FF' }] } });
    expect(facts(change).peer.name).toBe('the radio 02:00:5E:10:00:0B');
  });

  it('survives a proposer that sends something else as the ends', () => {
    for (const ends of [undefined, null, 'x', { a: 1 }, [null, 3, { mac: 7 }]]) {
      expect(facts(moveHome({ radio: { ends } })).peer.name).toBe('the radio 02:00:5E:10:00:0B');
    }
  });

  it('is one radio however its MAC is written', () => {
    expect(sameMac('02:00:5E:10:00:0B', '0200.5e10.000b')).toBe(true);
    expect(sameMac('02:00:5E:10:00:0B', '02:00:5E:10:00:0C')).toBe(false);
    expect(sameMac(undefined, undefined)).toBe(false);
    expect(sameMac('', '')).toBe(false);
  });
});

describe('figures', () => {
  it('shows the control frequency beside a channel whose centre is another number', () => {
    expect(channelInFull({ control_mhz: 5795, width_mhz: 40, offset_mhz: 10 })).toBe('5805/40 (control 5795)');
    expect(channelInFull({ control_mhz: 5745, width_mhz: 20, offset_mhz: 0 })).toBe('5745/20');
  });

  it('gives a wait in seconds, and in minutes too once seconds stop saying much', () => {
    expect(inSeconds(60)).toBe('60\u00a0s');
    expect(inSeconds(870)).toBe('870\u00a0s (14m 30s)');
  });
});

describe('what a radio change says of itself', () => {
  it('names the radio, the channel it leaves and the one it goes to', () => {
    expect(whatItDoes(facts(retune()))).toBe(
      'Moves wlan1 of TOWER-A from 5755/40 (control 5745) to 5805/40 (control 5795).',
    );
  });

  it('says of a move home that it goes back, and that the link may be down already', () => {
    const home = facts(moveHome());
    expect(kindLabel(home)).toBe('Move home');
    expect(whatItDoes(home)).toContain('back to 5755/40');
    expect(linkEffect(home)).toMatch(/may be down already/);
  });

  it('tells of the sessions a move tears down, in both directions', () => {
    for (const change of [retune(), moveHome()]) {
      expect(linkEffect(facts(change))).toMatch(
        /sessions and routing adjacencies across this link will be torn down and rebuilt/i,
      );
    }
  });

  it('does not promise an effect the plan does not know', () => {
    const unknown = survey();
    unknown.targets[0]!.plan!.radio!.link_effect = 'unknown';
    expect(linkEffect(facts(unknown))).toMatch(/not known: count on it being down/);
    expect(linkEffect(facts(prepare()))).toMatch(/not known/);
    expect(linkEffect(facts(drill(1)))).toMatch(/link stays up/);
    expect(linkEffect(facts(drill(2)))).toMatch(/may restart it/);
  });
});

describe('approving', () => {
  it('states the worst outage, not only the hoped-for one', () => {
    expect(approveSentence(facts(retune()), 'critical')).toBe(
      'Approving lets Nocturne move TOWER-A to 5805/40 at critical risk. The link can be down for up to 870\u00a0s (14m 30s).',
    );
  });

  it('makes the person say that an unread slave looks on the new channel', () => {
    expect(approveSentence(facts(masterOnly()), 'high')).toContain(
      'The radio 02:00:5E:10:00:0B cannot be read: by approving you state that it looks on 5805/40.',
    );
    // A move home goes where the slave already looked, and asks for no such statement.
    expect(approveSentence(facts(moveHome()), 'high')).not.toMatch(/you state/);
  });

  it('says that the removal of a revert cannot be undone', () => {
    expect(approveSentence(facts(guardRemove()), 'high')).toMatch(/cannot be undone/);
  });

  it('gives the risk to the change and not to the clause before it', () => {
    expect(approveSentence(facts(prepare()), 'critical')).toBe(
      'Approving lets Nocturne add to the list of frequencies TOWER-B looks on, at critical risk. Every entry makes each later reconnection of this link a little slower, for good: Nocturne never takes one out again.',
    );
    expect(approveSentence(facts(drill(2)), 'medium')).toBe(
      'Approving lets Nocturne arm a revert on TOWER-A and wait until it has run, at medium risk.',
    );
    expect(approveSentence(facts(drill(2)), undefined)).toBe(
      'Approving lets Nocturne arm a revert on TOWER-A and wait until it has run.',
    );
  });
});

describe('a list that holds the frequency already', () => {
  const done = prepareNothing();

  it('says that nothing is sent, and asks nobody to approve it', () => {
    const why = 'The list on TOWER-B holds 5795\u00a0MHz already, so this plan sends nothing.';
    expect(linkEffect(facts(done))).toBe(why);
    expect(stateSentence('planned', facts(done), undefined)).toBe(`${why} The change can be cancelled.`);
    expect(approveSentence(facts(done), 'medium')).toBe(`${why} Approving it changes nothing on TOWER-B.`);
    expect(applySentence(facts(done))).toBe('Applying reads TOWER-B again and sends nothing.');
  });

  it('claims no list that was set, and no entries to take out, once it is applied', () => {
    expect(stateSentence('applied', facts(done), resultOf({ state: 'applied' }))).toBe(
      'Done: TOWER-B had what was asked for already, and nothing was sent.',
    );
    expect(noUndo(facts(done))).toBe('There is nothing to undo: nothing was sent.');
  });
});

describe('the state of a radio change', () => {
  it('does not call a failed move harmless', () => {
    const failed = resultOf({ state: 'failed', steps: steps('arm', 'armed', 'set', ['home', 'no', false]) });
    const text = stateSentence('failed', facts(retune()), failed);
    expect(text).toMatch(/something may be left for a person to do/);
    expect(text).not.toMatch(/nothing was left changed/i);
  });

  it('says so when it stopped before anything was sent', () => {
    const stopped = resultOf({ state: 'failed', steps: steps('lock', ['ledger', 'a revert is still armed', false]) });
    expect(anythingSent(stopped)).toBe(false);
    expect(stateSentence('failed', facts(retune()), stopped)).toMatch(/before anything was sent/);
  });

  it('claims neither when there is no record of what was sent', () => {
    expect(anythingSent(undefined)).toBeUndefined();
    expect(stateSentence('failed', facts(retune()), undefined)).toMatch(/no record of what was sent/);
    // What a restart of Nocturne leaves: a result, and nothing in it.
    const empty = resultOf({ state: 'failed', error: 'Nocturne was closed during the apply' });
    expect(anythingSent(empty)).toBeUndefined();
    expect(stateSentence('failed', facts(retune()), empty)).toMatch(/no record of what was sent/);
  });

  it('counts an arming that failed as something that was sent', () => {
    expect(anythingSent(resultOf({ steps: steps('lock', ['arm', 'the line was refused', false]) }))).toBe(true);
  });

  it('does not ask for the approval of a plan that has lapsed, nor call one approved for good', () => {
    expect(stateSentence('planned', facts(retune()), undefined)).toMatch(/Read the plan below, then approve it/);
    const planned = stateSentence('planned', facts(retune()), undefined, { lapsed: true });
    expect(planned).toBe('Nothing has been sent, and the plan has lapsed: plan it again before it is approved.');
    const approved = stateSentence('approved', facts(retune()), undefined, { lapsed: true });
    expect(approved).toMatch(/the plan has lapsed since.*approve the new plan/);
  });

  it('names the channel a move was put back to', () => {
    expect(stateSentence('rolled_back', facts(retune()), undefined)).toBe('Put back: TOWER-A is on 5755/40 again.');
    expect(stateSentence('rolled_back', facts(moveHome()), undefined)).toBe('Put back: TOWER-A is on 5805/40 again.');
  });

  it('calls a dead-man that ran an ending, not something still to come', () => {
    expect(deviceState('guard_fired', 'rolled_back')?.label).toBe('Put back by the device');
    expect(deviceState('rolled_back', 'rolled_back')?.label).toBe('Put back');
    expect(deviceState('failed', 'failed')).toEqual({ tone: 'crit', label: 'Failed' });
  });

  it('does not say that a dead-man ran where the change was not put back', () => {
    // What the engine says today of a device it left with its switch armed: it is still to run.
    for (const state of ['failed', 'applying'] as const) {
      expect(deviceState('guard_fired', state)?.label).toBe('Dead-man switch will fire');
    }
  });

  it('says in passing how a radio change ended, and never that nothing was put back', () => {
    const ended = (state: ChangeState, result: Partial<TargetResult>) => {
      const change = retune({ state, result: resultOf(result) });
      return radioOutcome(change, facts(change));
    };
    expect(ended('rolled_back', { state: 'guard_fired', error: 'TOWER-B did not register in time' })).toEqual({
      title: 'Put back: TOWER-A is on 5755/40 again.',
      detail: 'TOWER-B did not register in time',
      tone: 'warn',
    });
    expect(ended('applied', { state: 'applied' })).toEqual({
      title: 'Done: the link was verified on 5805/40, and the dead-man was removed.',
      tone: 'ok',
    });
    expect(ended('applied', { state: 'applied', error: 'no last backup was taken' }).tone).toBe('warn');
    expect(ended('failed', { state: 'failed', steps: steps('set') }).tone).toBe('crit');
  });

  it('calls a device waiting only where no step of it was missed', () => {
    expect(deviceState('pending', 'applying')).toEqual({ tone: 'idle', label: 'Waiting' });
    expect(deviceState('pending', 'applying', 'unreadable')).toEqual({ tone: 'idle', label: 'Not known' });
    expect(deviceState('applying', 'applying', 'unreadable')).toEqual({ tone: 'idle', label: 'Not known' });
    expect(deviceState('pending', 'applying', 'reading')).toBeUndefined();
    // Whatever it had reached, nobody is at it any more.
    expect(deviceState('pending', 'applying', 'interrupted')?.label).toBe('Interrupted');
    expect(deviceState('applying', 'applying', 'interrupted')?.label).toBe('Interrupted');
    expect(deviceState('applying', 'applying')?.label).toBe('Applying');
  });

  it('never says that nothing was sent by a change Nocturne was closed in the middle of', () => {
    const before = [{ name: 'backup', ok: true, detail: '', at: 1 }];
    const unknown = { name: 'apply', ok: false, detail: 'nothing was written down after this began', at: 2 };
    expect(anythingSent({ sent: [], steps: before, state: 'failed' })).toBe(false);
    expect(anythingSent({ sent: [], steps: [...before, unknown], state: 'failed' })).toBe(true);
    // One that had not begun on the device holds no step, and did not touch it.
    expect(anythingSent({ sent: [], steps: [], state: 'skipped' })).toBe(false);
    expect(anythingSent({ sent: [], steps: [], state: 'failed' })).toBeUndefined();
  });
});

describe('stopping and undoing', () => {
  it('never says that a move stops where it is', () => {
    const text = stopSentence(facts(retune()));
    expect(text).toMatch(/sets 5755\/40 again and waits for the link to come home, for up to 360\u00a0s/);
  });

  it('says that nothing stops a scan', () => {
    expect(stopSentence(facts(survey()))).toMatch(/no command stops it/);
  });

  it('offers a way back for a move and says why the other kinds have none', () => {
    expect(noUndo(facts(retune()))).toBeUndefined();
    expect(noUndo(facts(prepare()))).toMatch(/does not take entries out of a slave’s list; this change adds 5795\u00a0MHz/);
    expect(noUndo(facts(survey()))).toMatch(/nothing to undo/);
    expect(noUndo(facts(drill(2)))).toMatch(/nothing to undo/);
    expect(noUndo(facts(guardRemove()))).toMatch(/cannot be undone/i);
  });

  it('promises only the channel back, never the configuration', () => {
    const question = undoQuestion(facts(retune()));
    expect(question.description).toMatch(/back to 5755\/40/);
    expect(question.description).toMatch(/Only the channel moves/);
    const undone = undoSentence('original', 'applied', facts(retune()));
    expect(undone).toBe('It moved TOWER-A back to 5755/40. Nothing else on the device was touched.');
    expect(undone).not.toMatch(/configuration/);
  });

  it('says on the undo itself where it goes, in every state', () => {
    const undo = facts(moveHome());
    for (const state of ['draft', 'planned', 'approved', 'applying', 'applied'] as const) {
      expect(undoSentence('undo', state, undo)).toContain('5755/40');
    }
    expect(undoSentence('undo', 'failed', undo)).toMatch(/still stands/);
  });
});

describe('the way back of a move', () => {
  const RADAR_HOME = {
    kind: 'radio_return_through_radar',
    subject: 'TOWER-A',
    why: 'The way back listens for radar for 60 s before the radio transmits.',
    command: '',
  };
  const through = (change: ChangeView) => {
    change.targets[0]!.plan!.protected_hits.push(RADAR_HOME);
    return change;
  };

  it('is offered for a move that was applied, and for nothing else', () => {
    const applied = retune({ state: 'applied' });
    expect(canUndo(facts(applied), applied)).toBe(true);
    const running = retune({ state: 'applying' });
    expect(canUndo(facts(running), running)).toBe(false);
    for (const other of [prepare, survey, guardRemove]) {
      const change = other({ state: 'applied' });
      expect(canUndo(facts(change), change)).toBe(false);
    }
  });

  it('is not offered for an undo: that is proposed again', () => {
    const undo = moveHome({ state: 'applied', over: { undoes: 'other' } });
    expect(canUndo(facts(undo), undo)).toBe(false);
  });

  it('is not offered to a radar channel, and the page says why', () => {
    const change = through(retune({ state: 'applied' }));
    expect(canUndo(facts(change), change)).toBe(false);
    expect(noUndo(facts(change), change)).toMatch(/the channel it left is a radar channel/);
    expect(noUndo(facts(retune()), retune())).toBeUndefined();
  });

  const notices = (change: ChangeView, undoes: Linked, undoneBy: Linked) =>
    radioNotices(undoNotices(change, undoes, undoneBy), facts(change), change.state, { undoes, undoneBy });
  const none: Linked = { status: 'loading' };
  const found = (change: ChangeView): Linked => ({ status: 'found', change });

  it('is told on both pages in the words of a move, never in those of a configuration', () => {
    const original = retune({ state: 'applied', over: { undone_by: 'undo' } });
    const undo = moveHome({ id: 'undo', state: 'planned', over: { undoes: original.id } });
    const [onOriginal] = notices(original, none, found(undo));
    expect(onOriginal?.sentence).toMatch(/^It moves TOWER-A back to 5755\/40\. .*nothing has been sent from it/);
    const [onUndo] = notices(undo, found(original), none);
    expect(onUndo?.sentence).toMatch(/^It moves TOWER-A back to 5755\/40, and that is not replaced by hand/);
    for (const notice of [onOriginal, onUndo]) expect(notice?.sentence).not.toMatch(/configuration|commands/);
  });

  it('still says that the other change could not be read', () => {
    const undo = moveHome({ id: 'undo', state: 'planned', over: { undoes: 'gone' } });
    const [notice] = notices(undo, { status: 'unreadable', message: 'the database is locked' }, none);
    expect(notice?.sentence).toMatch(/could not be read: the database is locked/);
    const original = retune({ state: 'applied', over: { undone_by: 'undo' } });
    const [other] = notices(original, none, { status: 'unreadable', message: 'the database is locked' });
    expect(other?.sentence).toBe('It could not be read: the database is locked');
  });
});

describe('what the names are typed for', () => {
  it('is something to do until it is approved, and a fact of the record afterwards', () => {
    const { approval } = retune({ state: 'approved' });
    expect(hitsText(2, { approval: undefined })).toBe('2 to confirm by name');
    expect(hitsText(2, { approval })).toBe('2 confirmed by name');
  });
});

describe('while it runs', () => {
  it('names the step it is at and how long that may take', () => {
    const rows = [
      { name: 'set', label: 'Set the frequency', status: 'done' as const },
      { name: 'follow', label: 'Peer registers', status: 'running' as const, detail: 'in progress, up to 180\u00a0s (3m)' },
      { name: 'verify', label: 'Verify', status: 'waiting' as const },
    ];
    expect(nowSentence(rows, facts(retune()), { status: 'known' })).toBe(
      'Now at “Peer registers”: in progress, up to 180\u00a0s (3m).',
    );
  });

  it('claims no step while none is known to run', () => {
    expect(nowSentence([], facts(retune()), { status: 'known' })).toBe(
      'The steps on TOWER-A fill in below as they happen.',
    );
  });

  it('says that it is being read, or why it could not be, instead of naming a step', () => {
    expect(nowSentence([], facts(retune()), { status: 'reading' })).toBe('Reading how far it is.');
    expect(nowSentence([], facts(retune()), { status: 'unreadable', why: 'the server is gone' })).toBe(
      'How far it is could not be read: the server is gone',
    );
    expect(stateSentence('applying', facts(retune()), undefined, { how: 'reading' })).toBe('Being applied now.');
    expect(stateSentence('applying', facts(retune()), undefined)).toMatch(/fill in as they happen/);
  });

  it('says of one that was broken off what the engine does when it starts, and calls it neither running nor over', () => {
    const interrupted = { status: 'interrupted' as const, why: 'the operation stopped unexpectedly (internal error)' };
    expect(nowSentence([], facts(prepare()), interrupted)).toBe(
      'The operation stopped unexpectedly (internal error). When Nocturne starts, it reads TOWER-B and TOWER-A again, waits until a dead-man that is still armed has run, and records here how the change ended.',
    );
    // A move home reads one end, and a survey arms nothing.
    expect(nowSentence([], facts(moveHome()), interrupted)).toMatch(/it reads TOWER-A again, waits until/);
    expect(nowSentence([], facts(survey()), interrupted)).not.toMatch(/dead-man/);
    expect(stateSentence('applying', facts(retune()), undefined, { how: 'interrupted' })).toBe(
      'It was stopped in the middle, and what became of it is not known yet.',
    );
  });
});

describe('applying', () => {
  it('says what is sent back when the link is not verified', () => {
    expect(applySentence(facts(retune()))).toMatch(
      /gives TOWER-B 180\u00a0s \(3m\) to follow. If the link is not verified, 5755\/40 is set again/,
    );
  });

  it('reads only the master on a move home', () => {
    expect(applySentence(facts(moveHome()))).toMatch(/^Applying reads TOWER-A again/);
    expect(applySentence(facts(retune()))).toMatch(/^Applying reads the radios again/);
  });
});

describe('the way to the device', () => {
  it('claims a direct way only as far as the walk could see', () => {
    expect(reachSentence('direct', 'TOWER-A', undefined)).toMatch(/as far as the walk below could see/);
  });

  it('treats a missing fact as a link in the way, and says so', () => {
    expect(reachSentence('unknown', 'TOWER-A', undefined)).toMatch(/treated as if it were reached across a link/);
  });

  it('names the link in the way', () => {
    expect(reachSentence('behind_link', 'TOWER-C', 'RIDGE-1 wlan2')).toContain('RIDGE-1 wlan2');
  });
});

describe('the setting that opens every unverified write', () => {
  const read = (change: ChangeView, allowed?: boolean) =>
    radioFacts(change, change.targets[0]!, NAMES, false, allowed)!;
  const AHEAD = ['draft', 'planned', 'approved'] as const;
  const PAST = ['applying', 'applied', 'failed', 'rolled_back'] as const;

  it('is what lets a plan ahead be applied, and what let one be that has been', () => {
    for (const allowed of [true, undefined]) {
      const move = read(retune(), allowed);
      for (const state of AHEAD) {
        expect(settingSentence(state, move)).toMatch(/^This plan can be applied only because .* is on; that setting also opens/);
      }
      for (const state of PAST) {
        expect(settingSentence(state, move)).toMatch(/^This plan could be applied only because .* was on; that setting also opens/);
      }
    }
  });

  it('is said to be off when it is, whatever it was when the plan was made', () => {
    for (const change of [retune(), retune({}, { setting_opened: false })]) {
      for (const state of AHEAD) {
        expect(settingSentence(state, read(change, false))).toMatch(
          /^As things stand Nocturne refuses to apply this plan: .* is off\. Turned on, it also opens/,
        );
      }
    }
    // What was applied is not refused any more, whatever the setting is by now.
    expect(settingSentence('applied', read(retune(), false))).toMatch(/^This plan could be applied only because/);
    expect(settingSentence('applied', read(retune({}, { setting_opened: false }), false))).toBeUndefined();
  });

  it('is not spoken of where nothing in the plan needs it', () => {
    expect(settingSentence('planned', read(labMove().change, false))).toBeUndefined();
  });
});

describe('text that is not ours', () => {
  it('ends a sentence once, whether the engine closed its own or not', () => {
    expect(asSentence('no answer within 10 s')).toBe('no answer within 10 s.');
    expect(asSentence('It did not answer.')).toBe('It did not answer.');
    expect(asSentence('')).toBe('');
  });

  it('keeps an operation’s own name when there is no word for it', () => {
    expect(operationWords('set_channel')).toBe('the line that sets the channel');
    expect(operationWords('something_new')).toBe('something_new');
  });

  it('does not let a network’s name turn the direction of the line around it', () => {
    expect(airText('abc\u202egnp.exe')).toBe('abc\ufffdgnp.exe');
    expect(airText('a\u200bb\u0007c')).toBe('a\ufffdb\ufffdc');
    expect(airText('Größe 5 ✓')).toBe('Größe 5 ✓');
  });
});
