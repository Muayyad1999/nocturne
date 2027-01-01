// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ANSWER_MS, parseHeartbeat, watchStream, type StreamWatch } from './streamWatch';

const BEAT = { intervalMs: 5_000, nextBytes: 0 };

describe('parseHeartbeat', () => {
  it('reads the interval and the size of a large event behind it', () => {
    expect(parseHeartbeat({ interval_ms: 5000 })).toEqual({ intervalMs: 5000, nextBytes: 0 });
    expect(parseHeartbeat({ interval_ms: 5000, next_bytes: 900_000 })).toEqual({ intervalMs: 5000, nextBytes: 900_000 });
  });

  it('takes no interval it could not live by', () => {
    for (const payload of [null, undefined, 5000, {}, { interval_ms: '5000' }, { interval_ms: 0 }, { interval_ms: NaN }, { interval_ms: 1e9 }]) {
      expect(parseHeartbeat(payload), JSON.stringify(payload)).toBeNull();
    }
  });
});

describe('watchStream', () => {
  const sendQuestion = vi.fn();
  const onDead = vi.fn();
  let watch: StreamWatch;

  beforeEach(() => {
    vi.useFakeTimers();
    sendQuestion.mockReset();
    onDead.mockReset();
    watch = watchStream({ sendQuestion, onDead });
  });

  afterEach(() => {
    watch.stop();
    vi.restoreAllMocks();
    vi.useRealTimers();
  });

  /**
   * Time in which this page did not run: the monotonic clock goes on, no timer
   * fires, and what was due fires when it is over.
   */
  const standStill = (ms: number) => {
    const clock = performance.now.bind(performance);
    const before = clock();
    vi.spyOn(performance, 'now').mockImplementation(() => clock() + ms);
    return before;
  };

  const hidden = () => vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);

  it('declares a stream dead a bit more than two intervals after the last frame, and says for how long', () => {
    watch.heard(BEAT);
    vi.advanceTimersByTime(12_499);
    expect(onDead).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(onDead).toHaveBeenCalledExactlyOnceWith(12_500);
    vi.advanceTimersByTime(600_000);
    expect(onDead).toHaveBeenCalledTimes(1);
  });

  it('follows the interval the server gives, whatever it is', () => {
    watch.heard({ intervalMs: 30_000, nextBytes: 0 });
    vi.advanceTimersByTime(74_999);
    expect(onDead).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(onDead).toHaveBeenCalledTimes(1);
  });

  it('takes any frame for a sign of life', () => {
    watch.heard(BEAT);
    for (let n = 0; n < 50; n += 1) {
      vi.advanceTimersByTime(9_000);
      watch.heard();
    }
    expect(onDead).not.toHaveBeenCalled();
    vi.advanceTimersByTime(12_500);
    expect(onDead).toHaveBeenCalledTimes(1);
  });

  it('counts from the last of many frames that came close together', () => {
    watch.heard(BEAT);
    for (let n = 0; n < 9; n += 1) {
      vi.advanceTimersByTime(100);
      watch.heard();
    }
    vi.advanceTimersByTime(12_400);
    expect(onDead).not.toHaveBeenCalled();
    vi.advanceTimersByTime(100);
    expect(onDead).toHaveBeenCalledExactlyOnceWith(12_500);
  });

  it('has no limit before the first sign of life', () => {
    watch.heard();
    watch.ask();
    watch.askUnlessJustHeard();
    vi.advanceTimersByTime(3_600_000);
    expect(onDead).not.toHaveBeenCalled();
    expect(sendQuestion).not.toHaveBeenCalled();
  });

  it('survives a server that is busy for some seconds', () => {
    watch.heard(BEAT);
    vi.advanceTimersByTime(12_000);
    watch.heard(BEAT);
    vi.advanceTimersByTime(12_000);
    watch.heard(BEAT);
    expect(onDead).not.toHaveBeenCalled();
    expect(sendQuestion).not.toHaveBeenCalled();
  });

  it('asks after a sleep instead of taking the silence for death', () => {
    watch.heard(BEAT);
    vi.advanceTimersByTime(3_000);
    standStill(8 * 3_600_000);
    vi.advanceTimersByTime(9_500);
    expect(sendQuestion).toHaveBeenCalledTimes(1);
    expect(onDead).not.toHaveBeenCalled();

    vi.advanceTimersByTime(ANSWER_MS - 1);
    watch.heard(BEAT);
    vi.advanceTimersByTime(5_000);
    expect(onDead).not.toHaveBeenCalled();
  });

  it('gives the stream up when it does not answer after the sleep', () => {
    watch.heard(BEAT);
    standStill(3_600_000);
    vi.advanceTimersByTime(12_500);
    expect(onDead).not.toHaveBeenCalled();
    vi.advanceTimersByTime(ANSWER_MS);
    expect(onDead).toHaveBeenCalledTimes(1);
  });

  it('asks when the page was too busy to hear', () => {
    watch.heard(BEAT);
    standStill(4_000);
    vi.advanceTimersByTime(12_500);
    expect(onDead).not.toHaveBeenCalled();
    expect(sendQuestion).toHaveBeenCalledTimes(1);
  });

  it('asks when it was held up at the very moment the silence was long enough', () => {
    // What came while the page stood still may be waiting behind this timer.
    watch.heard(BEAT);
    standStill(1_000);
    vi.advanceTimersByTime(12_500);
    expect(onDead).not.toHaveBeenCalled();
    expect(sendQuestion).toHaveBeenCalledTimes(1);
    watch.heard(BEAT);
    vi.advanceTimersByTime(ANSWER_MS);
    expect(onDead).not.toHaveBeenCalled();
  });

  it('notices within a minute and a half in a hidden page whose timers run once a minute', () => {
    hidden();
    watch.heard(BEAT);
    // The timer was due after 12.5 s and runs when the minute is full.
    standStill(60_000);
    vi.advanceTimersByTime(12_500);
    expect(onDead).toHaveBeenCalledTimes(1);
  });

  it('asks a hidden page’s stream after a sleep, too', () => {
    hidden();
    watch.heard(BEAT);
    standStill(3_600_000);
    vi.advanceTimersByTime(12_500);
    expect(onDead).not.toHaveBeenCalled();
    expect(sendQuestion).toHaveBeenCalledTimes(1);
  });

  it('waits for a large event that was announced, and no longer than a slow line needs for it', () => {
    // 125 kB at 8 kbit/s: 125 s on top of the ordinary patience.
    watch.heard({ intervalMs: 5_000, nextBytes: 125_000 });
    watch.ask();
    vi.advanceTimersByTime(ANSWER_MS + 124_999);
    expect(onDead).not.toHaveBeenCalled();
    watch.heard();
    // It has arrived: back to the ordinary limit.
    vi.advanceTimersByTime(12_500);
    expect(onDead).toHaveBeenCalledTimes(1);
  });

  it('speaks up while it waits for a large event, lest the server take it for gone', () => {
    watch.heard({ intervalMs: 5_000, nextBytes: 2_000_000 });
    vi.advanceTimersByTime(600_000);
    expect(onDead).not.toHaveBeenCalled();
    expect(sendQuestion).toHaveBeenCalledTimes(30);
  });

  it('gives an announced event up, too, when it never comes', () => {
    watch.heard({ intervalMs: 5_000, nextBytes: 125_000 });
    vi.advanceTimersByTime(137_499);
    expect(onDead).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(onDead).toHaveBeenCalledTimes(1);
  });

  it('asks once however many reasons there are, and not at all when something has just come', () => {
    watch.heard(BEAT);
    vi.advanceTimersByTime(4_000);
    watch.askUnlessJustHeard();
    expect(sendQuestion).not.toHaveBeenCalled();
    vi.advanceTimersByTime(2_000);
    watch.askUnlessJustHeard();
    watch.ask();
    watch.ask();
    expect(sendQuestion).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(ANSWER_MS);
    expect(onDead).toHaveBeenCalledTimes(1);
  });

  it('is not fooled by somebody setting the clock', () => {
    watch.heard(BEAT);
    vi.advanceTimersByTime(5_000);
    vi.setSystemTime(Date.now() + 86_400_000);
    watch.heard(BEAT);
    vi.advanceTimersByTime(12_000);
    expect(onDead).not.toHaveBeenCalled();
    vi.setSystemTime(Date.now() - 2 * 86_400_000);
    vi.advanceTimersByTime(500);
    expect(onDead).toHaveBeenCalledTimes(1);
  });

  it('says nothing after it was stopped', () => {
    watch.heard(BEAT);
    watch.stop();
    vi.advanceTimersByTime(60_000);
    expect(onDead).not.toHaveBeenCalled();
  });
});
