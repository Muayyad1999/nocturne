/**
 * How a page tells this screen what a person did with an alert there.
 *
 * Every change arrives as an event too, but the event stream can be down
 * while calls work: whoever acknowledges an alert in Monitoring must not go on
 * hearing it until the stream is back. The strip's own dialog has the runtime
 * in its hands; a page has these. Without a runtime — a build that has no
 * notification channels — nothing rings, and they do nothing.
 */

import type { Runtime } from './runtime';

type Told = Pick<Runtime, 'acknowledged' | 'readAgain' | 'toLocal'>;

let running: Told | null = null;

/** The shell's, on starting `runtime`; what it returns is for its end. */
export function reachable(runtime: Told): () => void {
  running = runtime;
  return () => {
    if (running === runtime) running = null;
  };
}

/** The engine has taken an acknowledgement given on this page: nothing of the alert rings here any more. */
export function alertAcknowledged(alertId: string): void {
  running?.acknowledged(alertId);
}

/**
 * A moment of the engine's on this computer's clock, which can be minutes off:
 * "3 seconds ago" and "since 14:02" are read beside the clock on the wall. The
 * engine's own where nothing here has measured the difference.
 */
export function onThisClock(engineTime: number): number {
  return running?.toLocal(engineTime) ?? engineTime;
}

/** Something else about what is firing was changed from this page, or turned out to be different. */
export function readFiringAgain(): void {
  running?.readAgain();
}
