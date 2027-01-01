/**
 * What is said about a session somebody asked for and did not get: two
 * failures are questions they can answer on the spot, and a message that
 * stays on the screen would lie on the answers.
 */

import { beforeEach, describe, expect, it } from 'vitest';
import { RpcError } from '@/api/errors';
import { useToasts } from '@/design/Toast';
import { useHostKeyQuestions } from './HostKeyDialog/asked';
import { useVaultGate } from './VaultGate/gate';
import { sayNotConnected } from './wayBackIn';

const toasts = () => useToasts.getState().toasts.map(({ title, description }) => [title, description]);

beforeEach(() => {
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  useHostKeyQuestions.setState({ asked: [], kept: {}, sought: null });
  useVaultGate.setState({ carriedOn: 1, sought: false });
});

describe('a session that was not opened', () => {
  it('over a refused host key, is the question about that key, and no message that lies on its buttons', () => {
    sayNotConnected('Could not connect', new RpcError('host_key', 'the key has changed', { host: 'SW-7', port: 2222 }));
    expect(useHostKeyQuestions.getState().asked).toEqual(['sw-7 2222']);
    expect(toasts()).toEqual([]);
  });

  it('behind the locked vault, is the question for the password', () => {
    sayNotConnected('Could not connect', new RpcError('unauthorized', 'the vault is locked', { reason: 'vault_locked' }));
    expect(useVaultGate.getState().carriedOn).toBeNull();
    expect(toasts()).toEqual([]);
  });

  it('for any other reason, is said in the words of the engine', () => {
    sayNotConnected('Could not connect', new RpcError('unauthorized', 'the device refused the password'));
    sayNotConnected('Could not connect', new RpcError('host_key', 'no key was sent'));
    expect(toasts()).toEqual([
      ['Could not connect', 'the device refused the password'],
      ['Could not connect', 'no key was sent'],
    ]);
    expect(useVaultGate.getState().carriedOn).toBe(1);
    expect(useHostKeyQuestions.getState().asked).toEqual([]);
  });
});
