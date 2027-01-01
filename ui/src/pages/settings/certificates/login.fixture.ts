import type { LoginState } from '@/api/types/core';

/** A login that was refused once at a device nobody read the lock of. For the tests. */
export function login(patch: Partial<LoginState> = {}): LoginState {
  return {
    device_id: 'd1',
    credential_id: 'c1',
    list: 'device',
    word: 'refused_or_locked',
    at: 1_000,
    worked_at: null,
    stopped: true,
    tries: 1,
    tries_left: null,
    limit: 3,
    locked_until: null,
    lock_from: 'assumed',
    lock: null,
    manual_tries: 5,
    manual_minutes: 30,
    may_try: true,
    again_at: null,
    basic: false,
    reached: {},
    who_else: null,
    ...patch,
  };
}
