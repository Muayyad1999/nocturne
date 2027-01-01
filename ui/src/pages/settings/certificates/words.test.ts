import { expect, it } from 'vitest';
import type { LoginState } from '@/api/types/core';
import { login } from './login.fixture';
import { aboutTheLock, countOf, outcomeOf, stateOf } from './words';

const said = (patch: Partial<LoginState>) => aboutTheLock(login(patch)).join(' ');

it('says what is assumed and what the manual says, and that it is no more than that', () => {
  expect(said({})).toBe(
    '1 wrong or unanswered try of ours counts there now. ' +
      'After how many it locks was not read from it, so Nocturne assumes 3. The manual says 5, and 30 minutes, but that can be set. ' +
      'The last one before the lock is never used, and what other programs tried Nocturne cannot see.',
  );
  expect(countOf(login())).toBe('1 of 3 assumed');
});

it('says what was read from the device as that', () => {
  const lock = { enabled: true, tries: 5, minutes: 30, forgets_s: 300, read_at: 0 };
  const read = { lock_from: 'device', limit: 5, tries: 2, tries_left: 3 } as const;
  expect(said({ ...read, lock })).toContain(
    '2 wrong or unanswered tries of ours count there now; 3 are left. ' +
      'It locks after 5 wrong tries for 30 minutes, and forgets one after 5 minutes. That was read from the device.',
  );
  expect(said({ ...read, lock: { ...lock, forgets_s: 0 } })).toContain('never forgets one by itself');
  expect(said({ ...read, lock: null })).toContain('How many are left is what the device said itself.');
  expect(countOf(login({ ...read, lock }))).toBe('2 of 5');

  const open = { ...lock, enabled: false };
  expect(said({ ...read, lock: open, limit: null, tries_left: null })).toContain('it locks nobody out');
  expect(countOf(login({ ...read, lock: open, limit: null }))).toBe('2');
});

it('puts what needs somebody first, and does not call a freed login good', () => {
  const order = [
    login({ word: 'locked' }),
    login(),
    login({ stopped: false }),
    login({ word: 'not_tried', stopped: false }),
    login({ word: 'worked', stopped: false }),
  ].map((entry) => stateOf(entry));
  expect(order.map(({ order }) => order)).toEqual([0, 1, 2, 3, 4]);
  expect(order.map(({ tone }) => tone)).toEqual(['crit', 'crit', 'warn', 'idle', 'ok']);
});

it('ends every sentence of somebody else once', () => {
  const tried = { ended: 'unclear', why: 'it said nothing.', way: 'web', certificate: null } as const;
  const { text } = outcomeOf({ ...tried, state: [], reached: { tls: true, port: 443 } }, false);
  expect(text).toBe('The try counts until the login works. it said nothing.');
});
