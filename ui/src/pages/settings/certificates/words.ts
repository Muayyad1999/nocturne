/**
 * What is said about a login at a device: how far it is from a lock, who says
 * so, and what came of a try. A camera that locks is out of reach for half an
 * hour, and the numbers decide whether somebody risks one more, so nothing
 * here sounds surer than it is.
 */

import type { LoginState, LoginTried, LoginWay, Reach } from '@/api/types/core';
import type { StatusTone } from '@/design/tone';
import { plural } from '@/lib/format';

export const WAYS: Record<LoginWay, string> = {
  web: 'Its own web interface',
  onvif: 'The open standard (ONVIF)',
  rtsp: 'A video stream (RTSP)',
};

/** One login of one device, whatever became of it. */
export function loginId({ device_id, credential_id, list }: LoginState): string {
  return `${device_id} ${credential_id ?? ''} ${list}`;
}

/** The pill of a login, and its place in the list: what needs somebody comes first. */
export function stateOf(login: LoginState): { tone: StatusTone; label: string; order: number } {
  switch (login.word) {
    case 'worked':
      return { tone: 'ok', label: 'Works', order: 4 };
    case 'not_tried':
      return { tone: 'idle', label: 'Not tried yet', order: 3 };
    case 'locked':
      return { tone: 'crit', label: 'Locked', order: 0 };
    case 'refused':
    case 'refused_or_locked': {
      const label = login.word === 'refused' ? 'Refused' : 'Refused or locked';
      return login.stopped ? { tone: 'crit', label, order: 1 } : { tone: 'warn', label, order: 2 };
    }
  }
}

/** "1 of 5", "1 of 3 assumed": the wrong tries of ours that count now. */
export function countOf({ tries, limit, lock_from }: LoginState): string {
  if (limit === null) return String(tries);
  return `${tries} of ${limit}${lock_from === 'assumed' ? ' assumed' : ''}`;
}

/** How long, in the largest unit that comes out even. */
function span(seconds: number): string {
  if (seconds % 86_400 === 0) return plural(seconds / 86_400, 'day');
  if (seconds % 3_600 === 0) return plural(seconds / 3_600, 'hour');
  if (seconds % 60 === 0) return plural(seconds / 60, 'minute');
  return plural(seconds, 'second');
}

/** What is known of the lock of this device, and what is not. */
export function aboutTheLock(login: LoginState): string[] {
  const said: string[] = [];
  const ours = login.tries === 0 ? 'None of our tries counts there now' : `${plural(login.tries, 'wrong or unanswered try', 'wrong or unanswered tries')} of ours ${login.tries === 1 ? 'counts' : 'count'} there now`;
  said.push(login.tries_left === null ? `${ours}.` : `${ours}; ${login.tries_left} ${login.tries_left === 1 ? 'is' : 'are'} left.`);

  const { lock } = login;
  if (lock && !lock.enabled) {
    said.push('By its own settings it locks nobody out.');
  } else if (lock) {
    const after = lock.tries === null ? 'It locks' : `It locks after ${plural(lock.tries, 'wrong try', 'wrong tries')}`;
    const lasts = lock.minutes === null ? '' : ` for ${plural(lock.minutes, 'minute')}`;
    const remembers =
      lock.forgets_s === null
        ? ''
        : lock.forgets_s === 0
          ? ', and never forgets one by itself'
          : `, and forgets one after ${span(lock.forgets_s)}`;
    said.push(`${after}${lasts}${remembers}. That was read from the device.`);
  } else if (login.lock_from === 'device') {
    said.push('How many are left is what the device said itself.');
  } else {
    const manual =
      login.manual_tries === null
        ? ''
        : ` The manual says ${login.manual_tries}${login.manual_minutes === null ? '' : `, and ${plural(login.manual_minutes, 'minute')}`}, but that can be set.`;
    said.push(`After how many it locks was not read from it, so Nocturne assumes ${login.limit ?? 3}.${manual}`);
  }
  said.push('The last one before the lock is never used, and what other programs tried Nocturne cannot see.');
  return said;
}

export function reachedOver({ tls, port }: Reach, way: LoginWay): string {
  const name = way === 'rtsp' ? 'RTSP' : 'HTTP';
  return tls ? `${name} inside TLS, port ${port}` : `${name} in clear, port ${port}`;
}

/** The device's or the engine's own words behind ours, as a sentence. */
function sentence(why: string | null): string {
  const text = why?.trim().replace(/\.+$/, '');
  return text ? ` ${text}.` : '';
}

/** What came of a try, in a word and a sentence. */
export function outcomeOf({ ended, why }: LoginTried, typed: boolean): { tone: 'ok' | 'warn' | 'crit'; title: string; text: string } {
  switch (ended) {
    case 'worked':
      return {
        tone: 'ok',
        title: 'The login works',
        text: typed
          ? 'It was not kept. To use it, store it under Credentials and give it to the device.'
          : `Nocturne may sign in with it by itself from now on.${sentence(why)}`,
      };
    case 'refused':
      return {
        tone: 'crit',
        title: 'The login was refused',
        text: `The device has counted a wrong try. Nothing signs in with this login by itself.${sentence(why)}`,
      };
    case 'not_allowed':
      return {
        tone: 'warn',
        title: 'The login is right, the account may not do this',
        text: `The device let it in and said no to the question.${sentence(why)}`,
      };
    case 'not_asked':
      return {
        tone: 'warn',
        title: 'The device did not ask for a login',
        text: 'It answered without one, so whether this login is right is not known. Anybody can ask it this.',
      };
    case 'unclear':
      return {
        tone: 'warn',
        title: 'The answer does not say',
        text: `The try counts until the login works.${sentence(why)}`,
      };
  }
}
