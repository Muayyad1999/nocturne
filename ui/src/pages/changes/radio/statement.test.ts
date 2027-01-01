import { describe, expect, it } from 'vitest';
import type { ChangeView, GuardEntry } from '@/api/types/changes';
import {
  guardEntry,
  masterOnly,
  moveHome,
  NAMES,
  NOW,
  retune,
  TOWER_B,
} from '../../../../tests/support/radioChanges';
import type { ArmedThere } from './statement';
import { applyLead, approveLead, statementOf } from './statement';
import { lapseOf } from './timing';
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

describe('what approving and applying stand for', () => {
  const HOUR = 3_600_000;
  const facts = radioFacts(retune(), retune().targets[0]!, NAMES, false)!;
  const fresh = lapseOf(NOW, 12, NOW);
  const old = lapseOf(NOW - 13 * HOUR, 12, NOW);

  it('is the plan above, what it can cost and until when it counts', () => {
    const lead = approveLead(facts, 'critical', fresh);
    expect(lead).toMatch(/^Approving lets Nocturne move TOWER-A to 5805\/40 at critical risk\./);
    expect(lead).toContain('The approval is bound to the plan above');
    expect(lead).toMatch(/The plan lapses at 2026-11-15 \d\d:\d\d.*, 12 hours after it was worked out\.$/);
    expect(applyLead(facts, fresh)).toMatch(/^Bound to this plan\. Applying reads the radios again .* The plan lapses at /);
  });

  it('promises nothing for a plan too old to be used, and sends the person to a new one', () => {
    for (const lead of [approveLead(facts, 'critical', old), applyLead(facts, old)]) {
      expect(lead).toMatch(
        /^By this computer’s clock the plan lapsed at .*, and Nocturne refuses a lapsed plan\. Plan it again, and approve the new plan\.$/,
      );
    }
  });

  it('says that the plan would be refused as things stand, instead of what applying it does', () => {
    const held = radioFacts(retune(), retune().targets[0]!, NAMES, false, false)!;
    expect(approveLead(held, 'critical', fresh)).toMatch(
      /^As things stand Nocturne refuses to apply this plan: .* is off\. Approving lets Nocturne move TOWER-A /,
    );
    expect(applyLead(held, fresh)).toMatch(/^Bound to this plan\. As things stand Nocturne refuses to apply this plan: /);
    expect(applyLead(held, fresh)).not.toMatch(/It arms the dead-man/);
  });

  it('names no time while the engine’s setting is not known', () => {
    expect(approveLead(facts, 'critical', undefined)).not.toMatch(/lapse/);
    expect(applyLead(facts, undefined)).not.toMatch(/lapse/);
  });
});

describe('what typing the name confirms, on a move home', () => {
  it('says that the link may be down, that nothing could be tested, and how it ends without a peer', () => {
    const { lead, points } = statement(moveHome(), read())!;
    expect(lead).toMatch(/Typing the name of TOWER-A confirms that you accept all of this/);
    expect(points).toEqual([
      'The link is down now, or may be by the time this is sent.',
      'Nocturne could not test the path, the signal or the list of TOWER-B before sending. The list the plan shows is the one last read, with its date.',
      'If TOWER-B does not register on 5755/40, TOWER-A is left exactly as it was found.',
      'What else was found in this plan: “Never checked on a real device”.',
    ]);
  });

  it('confirms whatever else the plan found as well, and nothing twice', () => {
    const change = moveHome();
    const hits = change.targets[0]!.plan!.protected_hits;
    const behind = { kind: 'radio_only_path', subject: 'RB2', command: '', why: 'It is behind this link.' };
    hits.push(behind, { ...behind, subject: 'RB3' });
    expect(statement(change, read())!.points.at(-1)).toBe(
      'What else was found in this plan: “Never checked on a real device”, “Devices behind this link”.',
    );
    change.targets[0]!.plan!.protected_hits = hits.filter((hit) => hit.kind === 'radio_link_down_return');
    expect(statement(change, read())!.points.at(-1)).toMatch(/is left exactly as it was found\.$/);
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
    expect(statement(moveHome(), read(guardEntry({ device_id: 'another' })))!.points.join()).not.toMatch(/revert/);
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
