import { describe, expect, it } from 'vitest';
import type { LedgerGuard, LinkDetail } from '@/api/types/radio';
import {
  channel,
  evaluation,
  ladder,
  link,
  proof,
  scored,
  towerLink,
  unprepared,
  type EndSeed,
  type LinkSeed,
} from '../../../../tests/support/radio';
import {
  drillCautions,
  homeOf,
  isComplete,
  leftovers,
  listOf,
  looksOn,
  moveCautions,
  toPrepare,
  waitForTheSlave,
  whyNoChoice,
  whyNoDrill,
  whyNoMove,
  whyNoPrepare,
  whyNoSurvey,
  whyNotThere,
  type Names,
} from './can';

const NAMES: Names = ['HILL-1', 'HILL-2'];

/** Both ends in the inventory, reached directly and tested: everything can be asked for. */
function ready(over: Partial<Omit<LinkSeed, 'master' | 'slave'>> & { master?: Partial<EndSeed>; slave?: Partial<EndSeed> } = {}): LinkDetail {
  const { master, slave, ...rest } = over;
  return link({
    id: 'rl',
    master: { name: 'HILL-1', device_id: 'd1', mac: '48:8f:5a:00:00:11', ...master },
    slave: { name: 'HILL-2', device_id: 'd2', mac: '48:8f:5a:00:00:12', ...slave },
    ladder: ladder(null, null, null, 'no move has been made'),
    proofs: [proof('p1', { device_id: 'd1' }), proof('p2', { device_id: 'd2', role: 'slave' })],
    ...rest,
  }).detail;
}

describe('a link everything can be asked of', () => {
  it('has a reason against nothing', () => {
    const detail = ready({ evaluation: evaluation('rl') });
    expect([
      whyNoSurvey(detail, 0, NAMES),
      whyNoSurvey(detail, 1, NAMES),
      whyNoDrill(detail, 0, NAMES),
      whyNoDrill(detail, 1, NAMES),
      whyNoPrepare(detail, NAMES),
      whyNoMove(detail, NAMES),
      whyNoChoice(detail, NAMES),
    ]).toEqual([null, null, null, null, null, null, null]);
  });

  it('can be asked for nothing while a change of it is being applied', () => {
    const detail = ready({ state: 'executing' });
    const wait = 'A change of this link is being applied. Ask again when it has ended.';
    for (const why of [whyNoSurvey(detail, 0, NAMES), whyNoDrill(detail, 1, NAMES), whyNoPrepare(detail, NAMES), whyNoMove(detail, NAMES)]) {
      expect(why).toBe(wait);
    }
  });
});

describe('an end Nocturne cannot write to', () => {
  it.each([
    ['not_in_inventory', 'HILL-2 was not found in the inventory.'],
    ['unreachable', 'HILL-2 does not answer.'],
    ['read_only', 'HILL-2 is read only: Nocturne cannot send it anything.'],
  ] as const)('is asked for nothing, and says that it is %s', (manageable, why) => {
    const detail = ready({ slave: { manageable } });
    expect(whyNoSurvey(detail, 1, NAMES)).toBe(why);
    expect(whyNoDrill(detail, 1, NAMES)).toBe(why);
    expect(whyNoPrepare(detail, NAMES)).toBe(why);
  });
});

describe('why an end is not surveyed', () => {
  it('is that a survey would cut the only way to it', () => {
    const through = ready({ slave: { reach: { reach: 'through_link' } } });
    expect(whyNoSurvey(through, 1, NAMES)).toBe(
      'HILL-2 is reached through its own link. A survey takes the link down, and if that radio did not return, nothing could bring it back: this is a blind end.',
    );
    const behind = ready({ master: { reach: { reach: 'behind_link', via: 'A to B' } } });
    expect(whyNoSurvey(behind, 0, NAMES)).toContain('HILL-1 is reached across another link (A to B).');
  });

  it('is said of a way nobody knows as well, and not as if it were through the link', () => {
    const detail = ready({ slave: { reach: { reach: 'unknown' } } });
    expect(whyNoSurvey(detail, 1, NAMES)).toBe(
      'How HILL-2 is reached is not known, and only an end reached directly is surveyed.',
    );
  });

  it('is that the link is down', () => {
    expect(whyNoSurvey(ready({ master: { radio: { peers: 0 } } }), 0, NAMES)).toContain('only while the link is up');
  });

  it('is that the way was shown to be wrong at the latest change of the channel', () => {
    const detail = ready({
      master: { reach: { last_test: { passed: false, at: 0, change_id: 'ch-1', seen: 'HILL-1 answered nothing for 40 s' } } },
    });
    expect(whyNoSurvey(detail, 0, NAMES)).toBe(
      'The latest channel change of HILL-1 did not pass its reach test: HILL-1 answered nothing for 40 s. It is not surveyed until a move passes that test.',
    );
  });

  it('is what is known of radar on the channel a master is on now, and of no other', () => {
    const on = (radar: 'radar' | 'unknown', control = 5745) =>
      ready({ evaluation: evaluation('rl', { current: scored(control, { radar }) }) });
    expect(whyNoSurvey(on('radar'), 0, NAMES)).toContain('is on a radar channel');
    expect(whyNoSurvey(on('unknown'), 0, NAMES)).toContain('is not known, and a master is surveyed only where it is known not to be');
    // The link has moved since: what was said of the channel it left does not hold it here.
    expect(whyNoSurvey(on('radar', 5500), 0, NAMES)).toBeNull();
    // And a slave listens, whatever its master is on.
    expect(whyNoSurvey(on('radar'), 1, NAMES)).toBeNull();
  });

  it('does not come from an evaluation that failed', () => {
    const failed = evaluation('rl', { ok: false, current: scored(5745, { radar: 'radar' }) });
    expect(whyNoSurvey(ready({ evaluation: failed }), 0, NAMES)).toBeNull();
  });

  it('is left to the plan where the channel in use could not be scored', () => {
    expect(whyNoSurvey(ready({ evaluation: evaluation('rl', { current: null }) }), 0, NAMES)).toBeNull();
  });

  it('is that a slave would hear nothing but the channel it is on', () => {
    const narrow = { scan_list: '5745', scan_numbers: '5745', scan_opaque: null };
    expect(whyNoSurvey(ready({ slave: { radio: narrow } }), 1, NAMES)).toContain('looks only on the channel in use');
    // `default` names a list this page cannot read, which is not an empty one.
    expect(whyNoSurvey(ready({ slave: { radio: { ...narrow, scan_opaque: 'default' } } }), 1, NAMES)).toBeNull();
  });
});

describe('a test of the revert', () => {
  it('may be made where nothing else may, and says what it cannot see', () => {
    const detail = ready({ slave: { reach: { reach: 'through_link' } } });
    expect(whyNoDrill(detail, 1, NAMES)).toBeNull();
    expect(drillCautions(detail, 1, NAMES).join()).toContain('only the revert can bring it back');
  });

  it('says when no move could ever use it', () => {
    const detail = ready({ master: { reach: { reach: 'behind_link' } } });
    expect(drillCautions(detail, 0, NAMES).join()).toContain('no move could use this test today');
    expect(drillCautions(ready(), 0, NAMES)).toEqual([]);
  });

  it('is whole with a second stage of its own or one taken from another radio, and never with half', () => {
    expect(isComplete(proof('p'))).toBe(true);
    expect(isComplete(proof('p', { stages: { frame: true, real_line: false }, real_line_from: 'p9' }))).toBe(true);
    expect(isComplete(proof('p', { stages: { frame: true, real_line: false } }))).toBe(false);
    expect(isComplete(proof('p', { stages: { frame: false, real_line: true } }))).toBe(false);
  });
});

describe('why the slave’s list is not added to', () => {
  const untested = 'The revert has not been shown to work on HILL-2. Test it first: nothing is changed on a radio whose way back is unproven.';

  it('is that the revert was never tested there, or only half of it, or no longer counts', () => {
    const slave = { device_id: 'd2', role: 'slave' as const };
    for (const proofs of [
      [],
      [proof('p1', { device_id: 'd1' })],
      [proof('p2', { ...slave, valid: false, invalid_because: 'the software changed' })],
      [proof('p2', { ...slave, stages: { frame: true, real_line: false } })],
      [proof('p2', { ...slave, interface: 'wlan2' })],
      [proof('p2', { ...slave, kind: 'survey' })],
    ]) {
      expect(whyNoPrepare(ready({ proofs }), NAMES)).toBe(untested);
    }
  });

  it('is that it was tested while the slave was reached another way', () => {
    const detail = ready({
      slave: { reach: { reach: 'through_link' } },
      proofs: [proof('p2', { device_id: 'd2', role: 'slave', reach: 'direct' })],
    });
    expect(whyNoPrepare(detail, NAMES)).toBe(
      'The revert was tested on HILL-2 while it was reached another way, and that does not count now that it is reached through its own link. Test it again.',
    );
  });
});

describe('why the master is not moved', () => {
  it('is that Nocturne can write neither end', () => {
    expect(whyNoMove(ready({ control: 'none' }), NAMES)).toBe('Nocturne can write neither end of this link.');
  });

  it('is that nothing would bring it home', () => {
    const detail = ready({ master: { reach: { reach: 'through_link' } } });
    expect(whyNoMove(detail, NAMES)).toBe(
      'HILL-1 is reached through its own link, and Nocturne moves only a master that is reached directly: if the new channel turned bad, nothing would bring that one home.',
    );
  });

  it('is that somebody or something else sets its channel', () => {
    expect(whyNoMove(ready({ master: { radio: { auto_channel: true } } }), NAMES)).toContain('chooses its own channel');
    expect(whyNoMove(ready({ master: { radio: { managed_by: 'capsman' } } }), NAMES)).toContain('capsman owns the settings');
  });

  it('is that the radio left the channel it is set to by itself', () => {
    const detail = ready({ master: { radio: { configured_frequency: '5500' } } });
    expect(whyNoMove(detail, NAMES)).toContain('the radio moved by itself, and Nocturne does not push it back');
  });

  it('is what the backend says the test of the revert lacks', () => {
    const detail = ready({ ladder: ladder(null, null, 'the revert has not been tested on HILL-1 since its upgrade to 7.16', '') });
    expect(whyNoMove(detail, NAMES)).toBe(
      'A move waits for a passed test of the revert: the revert has not been tested on HILL-1 since its upgrade to 7.16.',
    );
  });

  it('is found in the proofs where the backend gives no reason of its own', () => {
    const silent = [{ rung: 2, done: false, missing: null }];
    expect(whyNoMove(ready({ ladder: silent }), NAMES)).toBeNull();
    expect(whyNoMove(ready({ ladder: silent, proofs: [] }), NAMES)).toContain('has not been shown to work on HILL-1');
  });

  it('is that its revert was tested while it was reached another way, which the rung does not say', () => {
    const done = ladder(null, null, null, 'no move has been made through Nocturne');
    const before = [proof('p1', { device_id: 'd1', reach: 'through_link' })];
    expect(whyNoMove(ready({ ladder: done, proofs: before }), NAMES)).toContain(
      'The revert was tested on HILL-1 while it was reached another way',
    );
    expect(whyNoMove(ready({ ladder: done, proofs: [...before, proof('p2', { device_id: 'd1' })] }), NAMES)).toBeNull();
    // Without a proof to look at, the rung is believed.
    expect(whyNoMove(ready({ ladder: done, proofs: [] }), NAMES)).toBeNull();
  });

  it('is that its width was not read, because a move keeps it', () => {
    const detail = ready({ master: { radio: { width_mhz: null, offset_mhz: null } } });
    expect(whyNoMove(detail, NAMES)).toContain('was not read in full');
    expect(whyNoChoice(detail, NAMES)).toContain('Read the radios again first');
  });
});

describe('a channel to move to', () => {
  const there = channel(5785);

  it('is refused where the slave would not look, which would take the link down for nothing', () => {
    expect(whyNotThere(ready(), NAMES, there, null)).toContain('HILL-2 does not look on');
    expect(whyNotThere(ready(), NAMES, channel(5795), null)).toBeNull();
  });

  it('is not the one the link is on', () => {
    expect(whyNotThere(ready(), NAMES, channel(5745), null)).toBe('The link is on 5755/40 already.');
  });

  it('is always open when the link came from it: the slave’s list was ready before that move', () => {
    expect(whyNotThere(ready(), NAMES, there, there)).toBeNull();
  });

  it('is left to the person where the slave cannot be read', () => {
    const detail = ready({ slave: { device_id: undefined } });
    expect(detail.link.control).toBe('master_only');
    expect(whyNotThere(detail, NAMES, there, null)).toBeNull();
    expect(moveCautions(detail, NAMES, there, null).join()).toContain('you state that it will find the new channel');
  });

  it('comes with what a person should know before asking', () => {
    const down = ready({ master: { radio: { peers: 0 } } });
    expect(moveCautions(down, NAMES, there, null).join()).toContain('planned only while the link is up');
    expect(moveCautions(down, NAMES, there, there)).toEqual([]);
    const failed = ready({ master: { reach: { last_test: { passed: false, at: 0, change_id: 'ch-1', seen: '' } } } });
    expect(moveCautions(failed, NAMES, there, null).join()).toContain('did not show HILL-1 answering while its link was down.');
    expect(moveCautions(ready(), NAMES, there, null)).toEqual([]);
  });
});

describe('the way home', () => {
  const step = { at: 1, from: channel(5745), to: channel(5785) };

  it('leads to where the latest move approved here left, and to nowhere after anybody else’s', () => {
    expect(homeOf([{ ...step, by: 'person' }])).toEqual(channel(5745));
    expect(homeOf([{ ...step, by: 'device' }, { ...step, by: 'person' }])).toBeNull();
    expect(homeOf([])).toBeNull();
    expect(homeOf(undefined)).toBeNull();
  });

  it('ends at home: the channel a move back left is no way back', () => {
    const there = { ...step, by: 'person' } as const;
    const back = { at: 2, from: step.to, to: step.from, by: 'person' } as const;
    // Newest first, as the page reads them.
    expect(homeOf([back, there])).toBeNull();
    expect(homeOf([there, back, there])).toEqual(channel(5745));
    expect(homeOf([{ ...back, to: channel(5765) }, there])).toEqual(channel(5785));
    // What came before somebody else's move says nothing of what is home now.
    expect(homeOf([back, { ...there, by: 'outside' }])).toEqual(channel(5785));
  });

  it('is asked of the slave’s list like any other channel once the link is home', () => {
    const at = { radio: { scan_numbers: '5745' } };
    const moves = [
      { at: 2, from: channel(5785), to: channel(5745), by: 'person' },
      { at: 1, from: channel(5745), to: channel(5785), by: 'person' },
    ] as const;
    expect(whyNotThere(ready({ slave: at }), NAMES, channel(5785), homeOf(moves))).toContain('does not look on 5785');
  });
});

describe('a channel that waits for the slave’s list', () => {
  const waits = (over: Partial<EndSeed> = {}) => ready({ evaluation: unprepared('rl'), slave: over });

  it('is one that nothing but that list keeps from being offered', () => {
    // 5510/40 is not on the list either, and it is a radar channel: preparing the slave would cure nothing.
    expect(waitForTheSlave(waits())).toEqual([channel(5785)]);
    expect(toPrepare(waits())).toEqual(channel(5785));
  });

  it('waits no longer once the slave looks there', () => {
    expect(waitForTheSlave(waits({ radio: { scan_numbers: '5745,5785' } }))).toEqual([]);
    expect(toPrepare(waits({ radio: { scan_numbers: '5745,5785' } }))).toBeNull();
  });

  it('is found by its name in the finding where the master’s own unknowns stand beside it', () => {
    const reasons = ['radar status unknown: the master cannot be asked', 'the slave does not look on 5785: prepare it first'];
    const detail = ready({ evaluation: unprepared('rl', { candidates: [scored(5785, { not_a_target: reasons })] }) });
    expect(toPrepare(detail)).toEqual(channel(5785));
  });

  it('is the recommended one where that has left the list since', () => {
    expect(toPrepare(ready({ evaluation: evaluation('rl') }))).toEqual(channel(5785));
  });

  it('is none where nothing asks for it: an evaluation that failed, or one that stays for another reason', () => {
    expect(toPrepare(ready({ evaluation: unprepared('rl', { ok: false }) }))).toBeNull();
    expect(toPrepare(ready({ evaluation: unprepared('rl', { findings: [] }) }))).toBeNull();
    expect(toPrepare(ready())).toBeNull();
  });
});

describe('what a slave looks on', () => {
  const [, slave] = ready().ends;
  const radio = slave.radio;
  if (!radio) throw new Error('the slave of the tests has a radio');

  it('is the plain numbers of its list: a name on it says nothing of a frequency', () => {
    expect(listOf(radio)).toEqual({ numbers: [5745, 5795], opaque: ['default'] });
    expect(looksOn(slave, 5795)).toBe(true);
    expect(looksOn(slave, 5785)).toBe(false);
  });

  it('is what the device says it walks, once that read was checked against a real one', () => {
    const walks = { ...radio, scan_effective: '5745,5765,5785' };
    expect(looksOn({ ...slave, radio: walks, unverified: false }, 5785)).toBe(true);
    expect(looksOn({ ...slave, radio: walks, unverified: false }, 5795)).toBe(false);
    expect(looksOn({ ...slave, radio: walks, unverified: true }, 5785)).toBe(false);
  });

  it('is not known where the list was not read', () => {
    const bare = { ...radio, scan_list: null, scan_numbers: null, scan_opaque: null };
    expect(looksOn({ ...slave, radio: bare }, 5785)).toBeNull();
    expect(looksOn({ ...slave, radio: null }, 5785)).toBeNull();
    expect(listOf(bare)).toBeNull();
  });

  it('is told from the list as it is written where nobody took it apart', () => {
    expect(listOf({ ...radio, scan_numbers: null, scan_opaque: null })).toEqual({ numbers: [5745, 5795], opaque: ['default'] });
  });
});

describe('a revert that was left armed', () => {
  const detail = towerLink().detail;
  const entry: LedgerGuard = {
    device_id: 'd-tower-b',
    mac: '48:8f:5a:00:00:02',
    name: 'guard-1',
    change_id: 'ch-1',
    restores: [],
    armed_at: 0,
    due_at: 0,
    open: true,
  };

  it('belongs to the end whose device it names', () => {
    expect(leftovers([entry], detail, 1)).toEqual([entry]);
    expect(leftovers([entry], detail, 0)).toEqual([]);
  });

  it('is found again by the radio itself when the device was deleted and added anew', () => {
    const old = { ...entry, device_id: 'd-gone', mac: '48:8F:5A:00:00:02' };
    expect(leftovers([old], detail, 1)).toEqual([old]);
  });

  const armed = (device_id: string, restores: LedgerGuard['restores'] = []): LedgerGuard[] => [
    { ...entry, device_id, mac: null, restores },
  ];
  const home = channel(5765);

  it('stops every other request of the link, whichever of the two radios has it', () => {
    for (const [device, name] of [['d1', 'HILL-1'], ['d2', 'HILL-2']] as const) {
      const why = `A revert that was left armed on ${name} may still run. Nothing else is planned for this link until it is gone.`;
      const ledger = armed(device);
      expect([
        whyNoSurvey(ready(), 0, NAMES, ledger),
        whyNoDrill(ready(), 1, NAMES, ledger),
        whyNoPrepare(ready(), NAMES, ledger),
        whyNoMove(ready(), NAMES, ledger),
      ]).toEqual([why, why, why, why]);
    }
    expect(whyNoMove(ready(), NAMES, armed('d-elsewhere'))).toBeNull();
  });

  it('lets the link go home ahead of one on the slave that cannot undo that, and nowhere else', () => {
    for (const harmless of [armed('d2'), armed('d2', [{ property: 'scan-list', value: 'default,5745,5765' }])]) {
      expect(whyNoMove(ready(), NAMES, harmless, home)).toBeNull();
      expect(whyNotThere(ready(), NAMES, home, home, harmless)).toBeNull();
      expect(moveCautions(ready(), NAMES, home, home, harmless).join()).toContain('This move goes ahead of it');
      expect(whyNotThere(ready(), NAMES, channel(5795), home, harmless)).toContain('Only a move back to 5775/40 can go ahead of it.');
    }
    // On the master, or putting back a list without that channel, it stops this too.
    expect(whyNoMove(ready(), NAMES, armed('d1'), home)).toContain('left armed on HILL-1');
    expect(whyNoMove(ready(), NAMES, armed('d2', [{ property: 'scan-list', value: '5745,57650' }]), home)).toContain('left armed on HILL-2');
    expect(moveCautions(ready(), NAMES, home, home, [])).toEqual([]);
  });

  it('is none once it was seen gone, nor while a change of the link still needs it', () => {
    expect(leftovers([{ ...entry, open: false }], detail, 1)).toEqual([]);
    expect(leftovers([entry], { ...detail, link: { ...detail.link, state: 'executing' } }, 1)).toEqual([]);
    expect(leftovers(undefined, detail, 1)).toEqual([]);
  });
});
