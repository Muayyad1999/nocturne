import { expect, it } from 'vitest';
import { pingWords } from './Ping';

const answered = (received: number, avg_ms: number | null, sent = 3) =>
  pingWords({ state: 'succeeded', error: null, result: { address: '10.0.0.1', sent, received, avg_ms } });

it('says in one line whether it answers, and how fast', () => {
  expect(answered(3, 0.42)).toEqual({ tone: 'ok', headline: 'It answers: 3 of 3, 0.4 ms' });
  expect(answered(3, 142.4).headline).toBe('It answers: 3 of 3, 142 ms');
  expect(answered(2, 12)).toMatchObject({ tone: 'warn', headline: 'It answers, but not every ping: 2 of 3, 12 ms' });
});

it('does not take silence for proof that it is switched off', () => {
  const words = answered(0, null);
  expect(words.headline).toBe('No answer to 3 pings');
  expect(words.detail).toContain('may be switched off');
  expect(words.detail).toContain('may not let a ping through');
});

it('keeps a ping that could not be sent apart from one nobody answered', () => {
  const words = pingWords({ state: 'failed', error: 'this machine may not send pings', result: null });
  expect(words.headline).toBe('The ping could not be sent');
  expect(words.detail).toBe('this machine may not send pings');
});
