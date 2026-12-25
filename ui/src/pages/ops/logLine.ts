/**
 * A line of the shift log while it is typed, and what it is about.
 *
 * The page a person is on says what they are looking at. A line written there
 * is about that, and the person can say it is not.
 */

import type { LogAddParams, LogLine } from '@/api/types/ops';
import { lastTimeItWas } from './moments';

/** What this browser keeps of a line until the engine has it. */
export interface Typed {
  text: string;
  /** Whom somebody rang; `null` for a line that is no call. */
  called: string | null;
  /** The time of day it happened, as typed; empty is now. */
  time: string;
}

export const freshLine = (): Typed => ({ text: '', called: null, time: '' });

export function isTyped(value: unknown): value is Typed {
  if (typeof value !== 'object' || value === null) return false;
  const line = value as Record<string, unknown>;
  return (
    typeof line.text === 'string' &&
    (line.called === null || typeof line.called === 'string') &&
    typeof line.time === 'string'
  );
}

/** The records an address names. */
export interface About {
  device_id?: string;
  alert_id?: string;
  incident_id?: string;
}

/**
 * What somebody is looking at, read from the address of the page. Only what
 * an address says for certain: a page that shows forty devices is about none
 * of them.
 */
export function aboutAddress(pathname: string, search: string): About {
  const params = new URLSearchParams(search);
  const about: About = {};
  const path = /^\/devices\/([^/]+)/.exec(pathname);
  const device = path?.[1] ? decoded(path[1]) : params.get('device');
  if (device) about.device_id = device;
  const alert = params.get('alert');
  if (alert && pathname.startsWith('/monitoring')) about.alert_id = alert;
  const incident = params.get('incident');
  if (incident && pathname.startsWith('/ops')) about.incident_id = incident;
  return about;
}

/** A half-typed `%` in an address names nothing, and must not break the page. */
function decoded(part: string): string | null {
  try {
    return decodeURIComponent(part);
  } catch {
    return null;
  }
}

/** What to send, or what is missing before it can be. */
export function lineToSend(
  typed: Typed,
  author: string,
  about: About,
  now: number,
): { send: LogAddParams } | { missing: 'words' | 'time' | 'author' } {
  const text = typed.text.trim();
  const called = typed.called?.trim() ?? '';
  if (text === '' && called === '') return { missing: 'words' };
  let at: number | undefined;
  if (typed.time !== '') {
    const time = lastTimeItWas(typed.time, now);
    if (time === null) return { missing: 'time' };
    at = time;
  }
  if (author.trim() === '') return { missing: 'author' };
  return {
    send: {
      text,
      author: author.trim(),
      ...(called === '' ? {} : { called }),
      ...(at === undefined ? {} : { at }),
      ...about,
    },
  };
}

/** The same line once more, for whoever removed it by mistake. */
export function lineAgain(line: LogLine): LogAddParams {
  return {
    text: line.text,
    at: line.at,
    author: line.author,
    ...(line.called ? { called: line.called } : {}),
    ...(line.device ? { device_id: line.device.id } : {}),
    ...(line.alert ? { alert_id: line.alert.id } : {}),
    ...(line.incident_ids[0] ? { incident_id: line.incident_ids[0] } : {}),
  };
}
