import { expect, it, vi } from 'vitest';
import { alertAcknowledged, onThisClock, reachable, readFiringAgain } from './reach';

const runtime = () => ({ acknowledged: vi.fn(), readAgain: vi.fn(), toLocal: (at: number) => at + 5 });

it('a page reaches the runtime that runs now, also when the one before it ends late', () => {
  const [first, second] = [runtime(), runtime()];
  const endFirst = reachable(first);
  const endSecond = reachable(second);
  endFirst();
  alertAcknowledged('a1');
  expect(second.acknowledged).toHaveBeenCalledExactlyOnceWith('a1');
  expect(first.acknowledged).not.toHaveBeenCalled();
  expect(onThisClock(100)).toBe(105);
  endSecond();
});

it('without a runtime nothing rings, and a page that tells it so does no harm', () => {
  const ended = runtime();
  reachable(ended)();
  alertAcknowledged('a1');
  readFiringAgain();
  expect(ended.acknowledged).not.toHaveBeenCalled();
  expect(ended.readAgain).not.toHaveBeenCalled();
  expect(onThisClock(100), 'the engine’s clock is all there is to go by').toBe(100);
});
