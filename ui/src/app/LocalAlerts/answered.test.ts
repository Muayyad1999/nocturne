import { expect, it } from 'vitest';
import { RpcError } from '@/api/errors';
import { standsFirst, standsWords, whenWords } from './answered';

it('how long ago is said in the words people use, and a clock that is a little ahead is no time at all', () => {
  const now = new Date(2026, 11, 5, 14, 30).getTime();
  expect([-5_000, 0, 999, 1_000, 59_999, 60_000, 3_599_999].map((ms) => whenWords(now - ms, now))).toEqual([
    'just now',
    'just now',
    'just now',
    '1 second ago',
    '59 seconds ago',
    '1 minute ago',
    '59 minutes ago',
  ]);
  expect(whenWords(now - 3_600_000, now)).toBe('at 13:30');
  expect(whenWords(now - 86_400_000, now)).toBe('at 14:30 on 2026-12-04');
});

it('only a conflict that says when names somebody', () => {
  const stands = { by: ' Sara ', at: 1_000, note: '' };
  expect(standsFirst(new RpcError('conflict', 'taken', stands))).toEqual({ by: 'Sara', at: 1_000, note: null });
  expect(standsWords({ by: null, at: 1_000, note: 'on it' }, 4_000)).toBe('Somebody acknowledged this 3 seconds ago: “on it”.');
  for (const other of [new RpcError('conflict', 'it has resolved'), new RpcError('internal', 'x', stands), new Error('x'), null])
    expect(standsFirst(other)).toBeNull();
});
