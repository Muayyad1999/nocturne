// @vitest-environment happy-dom
import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import { useVaultGate } from '@/app/VaultGate/gate';
import { steps, useSteps } from '../door/steps';
import { byName, click, mount, settle, type, unmount } from '../shared/testingDom';
import { SecretsCard } from './SecretsCard';

const backend = vi.hoisted(() => ({ rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>() }));
vi.mock('@/api/client', () => ({ rpc: backend.rpc, subscribe: () => () => undefined }));

const CODE = 'not-a-real-code';
let isBehind = false;

beforeEach(() => {
  isBehind = false;
  vi.spyOn(document, 'hidden', 'get').mockImplementation(() => isBehind);
  backend.rpc.mockReset();
  backend.rpc.mockImplementation(async (method) => {
    if (method === 'app.methods') return ['places.secret.names'];
    if (method === 'places.secret.names') {
      return { rows: [{ name: 'Door code', wifi: false, changed_at: 1, by: { id: 'local', name: 'This computer' } }] };
    }
    if (method === 'places.secret.show') return { text: CODE, hide_at: Date.now() + 30_000 };
    if (method === 'places.secret.set') return { step: 5, ops: [] };
    throw new Error(`nobody asks for ${method} here`);
  });
});
afterEach(() => {
  unmount();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const shown = () => document.body.textContent ?? '';

async function open() {
  mount(
    <QueryClientProvider client={createQueryClient()}>
      <SecretsCard of="place:b2a" name="Closet 2A" />
    </QueryClientProvider>,
  );
  for (let n = 0; n < 50 && !shown().includes('Door code'); n++) {
    await settle();
    await new Promise((done) => setTimeout(done, 5));
  }
}
async function show() {
  click(byName('button', 'Show Door code'));
  // `settle` waits by the clock, which stands still in the first test.
  await act(async () => void (await new Promise((done) => setImmediate(done))));
}

it('asks for the master password where the vault is locked, and does not only say so', async () => {
  useVaultGate.setState({ sought: false });
  await open();
  const answer = backend.rpc.getMockImplementation();
  backend.rpc.mockImplementation(async (method, params) => {
    if (method === 'places.secret.show') throw new RpcError('conflict', 'The vault is locked.', { reason: 'vault_locked' });
    return answer?.(method, params);
  });
  await show();
  expect(useVaultGate.getState().sought).toBe(true);
});

describe('taking back after a code', () => {
  const write = async (open: string, save: string) => {
    click(byName('button', open));
    await settle();
    type([...document.querySelectorAll<HTMLInputElement>('[role="dialog"] input')].at(-1) as HTMLInputElement, CODE);
    click(byName('[role="dialog"] button', save));
    await settle();
    await settle();
  };

  it('means the code that was just written, and after one was replaced nothing that was done before it', async () => {
    steps.forget();
    steps.made({ step: 1, title: 'SW-1 to Building B' });
    await open();
    await write('Add', 'Save');
    expect(useSteps.getState().made.map((one) => [one.step, one.title])).toEqual([
      [1, 'SW-1 to Building B'],
      [5, '“Alarm code” of Closet 2A'],
    ]);
    await write('Change Door code', 'Save');
    expect(useSteps.getState().made).toEqual([]);
  });
});

describe('a code on the screen', () => {
  it('is asked for by a person only, and hides itself after half a minute', async () => {
    await open();
    expect(backend.rpc.mock.calls.some(([method]) => method === 'places.secret.show')).toBe(false);
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] });
    await show();
    expect(shown()).toContain(CODE);
    act(() => void vi.advanceTimersByTime(29_000));
    expect(shown()).toContain(CODE);
    act(() => void vi.advanceTimersByTime(1_100));
    expect(shown()).not.toContain(CODE);
  });

  it('hides as soon as the window is behind another', async () => {
    await open();
    await show();
    expect(shown()).toContain(CODE);
    isBehind = true;
    act(() => void document.dispatchEvent(new Event('visibilitychange')));
    expect(shown()).not.toContain(CODE);
    // It is asked for again, and written down again, to be seen again.
    isBehind = false;
    act(() => void document.dispatchEvent(new Event('visibilitychange')));
    expect(shown()).not.toContain(CODE);
  });
});
