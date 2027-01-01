import { expect, it, vi } from 'vitest';
import { alertAcknowledged, reachable, readFiringAgain } from './reach';

const runtime = () => ({ acknowledged: vi.fn(), readAgain: vi.fn() });

it('a page reaches the runtime that runs now, also when the one before it ends late', () => {
  const [first, second] = [runtime(), runtime()];
  const endFirst = reachable(first);
  const endSecond = reachable(second);
  endFirst();
  alertAcknowledged('a1');
  expect(second.acknowledged).toHaveBeenCalledExactlyOnceWith('a1');
  expect(first.acknowledged).not.toHaveBeenCalled();
  endSecond();
});

it('without a runtime nothing rings, and a page that tells it so does no harm', () => {
  const ended = runtime();
  reachable(ended)();
  alertAcknowledged('a1');
  readFiringAgain();
  expect(ended.acknowledged).not.toHaveBeenCalled();
  expect(ended.readAgain).not.toHaveBeenCalled();
});
