import { describe, expect, it } from 'vitest';
import type { Reread, RereadOutcome } from '@/api/types/ipam';
import { changedText, groupByReason, outcomeOf, rereadWords, tablesText } from './reread';

const outcome = (device: string, reason: string): RereadOutcome => ({
  device_id: `id-${device}`,
  device,
  reason,
});

function result(over: Partial<Reread> = {}): Reread {
  return {
    asked: 3,
    answered: 3,
    partly: [],
    not_answered: [],
    not_asked: [],
    sync: {
      prefixes_added: 0,
      addresses_updated: 40,
      addresses_changed_hands: 0,
      addresses_withdrawn: 0,
      addresses_aged_out: 0,
      conflicts: 0,
    },
    ...over,
  };
}

describe('who answered', () => {
  it('names the silent ones also when the job counts as failed', () => {
    const silent = result({ answered: 0, not_answered: [outcome('DS1', 'timed out')] });
    expect(outcomeOf({ state: 'failed', result: silent })).toBe(silent);
    expect(outcomeOf({ state: 'succeeded', result: silent })).toBe(silent);
    expect(outcomeOf({ state: 'failed', result: null })).toBeNull();
    expect(outcomeOf({ state: 'cancelled', result: silent })).toBeNull();
    expect(outcomeOf({ state: 'running', result: null })).toBeNull();
    expect(outcomeOf(undefined)).toBeNull();
  });

  it('says how many, and turns from green when one is missing', () => {
    expect(rereadWords(result())).toMatchObject({ title: 'All 3 devices answered', tone: 'ok' });
    expect(rereadWords(result({ answered: 2 }))).toMatchObject({
      title: '2 of 3 devices answered',
      tone: 'warn',
    });
    expect(rereadWords(result({ answered: 0 }))).toMatchObject({
      title: 'None of the 3 devices answered',
      tone: 'crit',
    });
  });

  it('writes about one device as one device', () => {
    expect(rereadWords(result({ asked: 1, answered: 1 })).title).toBe('The device answered');
    expect(rereadWords(result({ asked: 1, answered: 0 })).title).toBe('The device did not answer');
  });

  it('keeps who did not answer apart from who was never asked', () => {
    const words = rereadWords(
      result({
        answered: 2,
        not_answered: [outcome('AS9', 'the connection timed out')],
        not_asked: [outcome('UPS', 'only watched, there is no way to log in')],
      }),
    );
    expect(words.sections.map((section) => [section.id, section.groups[0]?.devices[0]?.name])).toEqual([
      ['not_answered', 'AS9'],
      ['not_asked', 'UPS'],
    ]);
  });

  it('a reason that forty devices share is one line and not forty', () => {
    const groups = groupByReason([
      outcome('SW1', 'the device type Generic CLI has no command for addresses'),
      outcome('AS9', 'the connection timed out'),
      outcome('SW2', 'the device type Generic CLI has no command for addresses'),
    ]);
    expect(groups.map((group) => group.devices.map((device) => device.name))).toEqual([
      ['SW1', 'SW2'],
      ['AS9'],
    ]);
  });

  it('a reason that begins with the name of the device does not say it twice', () => {
    const advice = 'SSH needs one. Assign a credential to the device.';
    const groups = groupByReason([
      outcome('core-1', `\`core-1\` has no credential with a user name; ${advice}`),
      outcome('dist-2', `\`dist-2\` has no credential with a user name; ${advice}`),
      outcome('AS9', 'AS9: the connection to 192.0.2.9:22 timed out'),
      // Another device's name is part of what is said.
      outcome('AS10', 'the jump host `core-1` has no credential with a user name'),
    ]);
    expect(groups.map((group) => [group.devices.length, group.reason])).toEqual([
      [2, `no credential with a user name; ${advice}`],
      [1, 'the connection to 192.0.2.9:22 timed out'],
      [1, 'the jump host `core-1` has no credential with a user name'],
    ]);
  });
});

describe('what it changed', () => {
  it('names what is different, in the order somebody would care', () => {
    const sync = {
      ...result().sync,
      addresses_changed_hands: 1,
      prefixes_added: 2,
      addresses_withdrawn: 3,
    };
    expect(changedText(result({ sync }))).toBe(
      '1 address has another holder, 2 blocks discovered, 3 addresses are no longer configured.',
    );
  });

  it('does not call the tables of those who were silent new', () => {
    expect(changedText(result({ answered: 2 }))).toBe(
      'Their tables are new, and none of them changed who has which address. What the others had is as old as it was.',
    );
    expect(changedText(result())).not.toContain('the others');
  });

  it('nothing different is an answer too, and nobody answering is another one', () => {
    expect(changedText(result())).toContain('none of them changed');
    expect(changedText(result({ asked: 1, answered: 1 }))).toContain('Its tables are new');
    expect(changedText(result({ answered: 0 }))).toBe(
      'What is shown here is as old as it was before.',
    );
  });
});

describe('how old the tables are', () => {
  const now = 10_000_000_000;
  const MINUTE = 60_000;

  it('gives the newest, and the oldest where it is another age', () => {
    expect(tablesText(now - 3 * MINUTE, now - 3 * MINUTE, now)).toBe('Tables read 3m ago');
    expect(tablesText(now - 180 * MINUTE, now - 3 * MINUTE, now)).toBe(
      'Tables read 3m ago, oldest 3h ago',
    );
  });

  it('a table of next year does not make the others a year old', () => {
    expect(tablesText(now - 180 * MINUTE, now + 370 * 1440 * MINUTE, now)).toBe(
      'Tables read by a clock ahead of this one, oldest 3h ago',
    );
  });

  it('no table at all is not an old table', () => {
    expect(tablesText(null, null, now)).toBe('No table has been read yet');
  });
});
