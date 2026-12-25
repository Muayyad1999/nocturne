import { describe, expect, it } from 'vitest';
import type { Reread, RereadOutcome } from '@/api/types/ipam';
import { changedText, groupByReason, rereadWords, tablesText } from './reread';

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

  it('nothing different is an answer too, and nobody answering is another one', () => {
    expect(changedText(result())).toContain('none of them changed');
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
      'Tables read 3m ago, the oldest 3h ago',
    );
  });

  it('no table at all is not an old table', () => {
    expect(tablesText(null, null, now)).toBe('No table has been read yet');
  });
});
