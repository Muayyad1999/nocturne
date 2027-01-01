// @vitest-environment happy-dom
/**
 * The question for the master password, as far as a DOM without an engine can
 * show: when it asks, what it does with what is typed, and what it leaves
 * behind. `tests/way-back-in.spec.ts` unlocks a real vault with it.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter, useLocation } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { INVALIDATION_WINDOW_MS, useRpc } from '@/api/hooks';
import { createQueryClient } from '@/api/queryClient';
import type { VaultStatus } from '@/api/types/core';
import type { Alert } from '@/api/types/monitor';
import { useCommands } from '@/app/CommandPalette/commands';
import { useToasts } from '@/design/Toast';
import { openVaultGate, VaultBand, VaultGate } from '.';
import { useVaultGate } from './gate';

/** What the stand-in engine says, was asked and tells. */
const engine = vi.hoisted(() => ({
  answers: {} as Record<string, (params: unknown) => unknown>,
  calls: [] as { method: string; params: unknown }[],
  listeners: new Map<string, Set<(event: unknown) => void>>(),
}));

vi.mock('@/api/client', () => ({
  rpc: async (method: string, params: unknown) => {
    engine.calls.push({ method, params });
    const answer = engine.answers[method];
    if (!answer) throw new RpcError('unknown_method', `unknown method: ${method}`);
    return answer(params);
  },
  subscribe: (topic: string, handler: (event: unknown) => void) => {
    const listeners = engine.listeners.get(topic) ?? new Set();
    listeners.add(handler);
    engine.listeners.set(topic, listeners);
    return () => listeners.delete(handler);
  },
}));

const MASTER = 'correct horse battery';
let vault: VaultStatus;

const pause = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

async function settle(): Promise<void> {
  await act(() => pause(INVALIDATION_WINDOW_MS + 20));
  // What that set off may ask for more, and a busy machine takes its time.
  for (let quiet = 0; quiet < 3; ) {
    await act(() => pause(0));
    quiet = client.isFetching() + client.isMutating() > 0 ? 0 : quiet + 1;
  }
}

/** The vault becomes this, for whatever reason: here or on another screen. */
async function become(state: VaultStatus['state'], since: number): Promise<void> {
  vault = { state, since };
  for (const listener of engine.listeners.get('vault.changed') ?? []) {
    act(() => listener({ topic: 'vault.changed', payload: vault, at: since }));
  }
  await settle();
}

let root: Root | null = null;
let client: QueryClient;
let path = '';

/** The page behind the question: where it is, and something it reads that needs the vault. */
function Page() {
  path = useLocation().pathname;
  const read = useRpc<string>('config.latest');
  return <article>{read.error ? read.error.message : read.data}</article>;
}

async function open(): Promise<void> {
  const host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  client = createQueryClient();
  act(() =>
    root?.render(
      <MemoryRouter initialEntries={['/devices']}>
        <QueryClientProvider client={client}>
          <Page />
          <VaultBand />
          <VaultGate />
        </QueryClientProvider>
      </MemoryRouter>,
    ),
  );
  await settle();
}

const gate = () => document.querySelector<HTMLElement>('[role="dialog"]');
const band = () => [...document.querySelectorAll('[role="status"]')].find((node) => node.textContent?.includes('The vault is locked:'));
const field = () => gate()?.querySelector<HTMLInputElement>('input[name="password"]') as HTMLInputElement;

function press(name: string): void {
  const button = [...document.querySelectorAll('button')].find(
    (candidate) => (candidate.getAttribute('aria-label') ?? candidate.textContent?.trim()) === name,
  );
  if (!button) throw new Error(`no button called “${name}”`);
  act(() => button.click());
}

function type(text: string): void {
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
  act(() => {
    setter?.call(field(), text);
    field().dispatchEvent(new Event('input', { bubbles: true }));
  });
}

/** As Enter in the field does. */
async function submit(): Promise<void> {
  act(() => gate()?.querySelector('form')?.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })));
  await settle();
}

function alert(patch: Partial<Alert>): Alert {
  return { id: 'a1', severity: 'critical', state: 'firing', title: 'Device down', device: 'CORE-SW1', ...patch } as Alert;
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vault = { state: 'locked', since: 1_000 };
  engine.calls = [];
  engine.answers = {
    'vault.state': () => vault,
    'vault.unlock': (params) => {
      if ((params as { password: string }).password !== MASTER) {
        throw new RpcError('unauthorized', 'the master password is wrong', { reason: 'wrong_password' });
      }
      vault = { state: 'unlocked', since: 2_000 };
      return vault;
    },
    'credentials.list': () => [{ id: 'c1', has_password: true, snmp: { has_community: true } }],
    'notify.channels.list': () => [{ id: 'n1', enabled: true, locked: true, held: 1 }],
    'logs.forward.list': () => [{ id: 'f1', kind: 'https_json', enabled: true, has_secret: true }],
    'ai.status': () => ({ configured: true }),
    'alerts.list': () => [],
  };
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  useVaultGate.setState({ carriedOn: null, sought: false });
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.replaceChildren();
  sessionStorage.clear();
  engine.listeners.clear();
});

describe('a locked vault', () => {
  it('asks on whatever page is open, and says what stands still until then', async () => {
    await open();
    expect(gate()?.textContent).toContain('Unlock Nocturne');
    expect(gate()?.textContent).toContain(
      'Until it is entered, devices cannot be logged in to, SNMP is not read, 1 notification channel sends nothing (1 notice waits), 1 log forwarder sends nothing, and the assistant takes no message.',
    );
    expect(document.activeElement).toBe(field());
    expect(field().type).toBe('password');
    expect(field().autocomplete).toBe('current-password');
  });

  it('is not asked about while it is open, or while its state is not known', async () => {
    vault = { state: 'open', since: 1 };
    await open();
    expect(gate()).toBeNull();
    // And nothing is looked up for a sentence nobody is shown.
    expect(engine.calls.map(({ method }) => method)).not.toContain('credentials.list');
    act(() => root?.unmount());

    engine.answers['vault.state'] = () => {
      throw new RpcError('unreachable', 'the engine does not answer');
    };
    await open();
    expect(gate()).toBeNull();
    expect(band()).toBeUndefined();
  });

  it('stays, with what was typed, when somebody presses beside it', async () => {
    await open();
    type('correct horse');
    act(() => document.querySelector('article')?.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })));
    expect(field().value).toBe('correct horse');
  });

  it('says that the key file is the wrong one, which no password would open', async () => {
    vault = { state: 'locked', since: 1_000, problem: 'foreign_key' };
    engine.answers['vault.unlock'] = () => {
      throw new RpcError('conflict', 'the file `vault.key` belongs to another vault', { reason: 'foreign_key' });
    };
    await open();
    expect(gate()?.textContent).toContain('The file vault.key belongs to another vault');
    expect(gate()?.textContent).not.toContain('behind a master password');
    type(MASTER);
    await submit();
    expect(gate()?.textContent).toContain('the file `vault.key` belongs to another vault');
    expect(gate()?.textContent).not.toContain('That is not the master password.');
  });

  it('opens with the right password, and says that what waited goes on', async () => {
    await open();
    type(MASTER);
    await submit();
    expect(gate()).toBeNull();
    expect(band()).toBeUndefined();
    expect(useToasts.getState().toasts.map((item) => item.title)).toEqual([
      'Unlocked. What waited for it goes on by itself.',
    ]);
  });

  it('says so when it was the wrong one, and keeps what was typed for the next try', async () => {
    await open();
    type('correct horse batter');
    await submit();
    expect(gate()?.textContent).toContain('That is not the master password.');
    expect(field().value).toBe('correct horse batter');
    expect([field().selectionStart, field().selectionEnd]).toEqual([0, 20]);
    expect(document.activeElement).toBe(field());
    // Only the engine was told what was typed.
    expect(JSON.stringify(useToasts.getState())).not.toContain('batter');
    expect(JSON.stringify([{ ...sessionStorage }, { ...localStorage }])).not.toContain('batter');

    type(MASTER);
    await submit();
    expect(gate()).toBeNull();
  });

  it('says how long the next try waits, and what else stood in the way', async () => {
    engine.answers['vault.unlock'] = () => {
      throw new RpcError('unauthorized', 'the master password is wrong', { reason: 'wrong_password', retry_in_ms: 4_000 });
    };
    await open();
    type('guess');
    await submit();
    expect(gate()?.textContent).toContain('the next one is looked at in 4 s');

    // Not the password: then it does not say that it was.
    engine.answers['vault.unlock'] = () => {
      throw new RpcError('unavailable', 'several master passwords are being tried at this moment', { reason: 'busy' });
    };
    await submit();
    expect(gate()?.textContent).toContain('several master passwords are being tried at this moment');
    expect(gate()?.textContent).not.toContain('That is not the master password');
  });

  it('shows that Caps Lock is on, and what is typed when asked to', async () => {
    await open();
    const key = (on: boolean) => {
      const event = new KeyboardEvent('keyup', { key: 'A', bubbles: true });
      Object.defineProperty(event, 'getModifierState', { value: (name: string) => on && name === 'CapsLock' });
      act(() => field().dispatchEvent(event));
    };
    key(true);
    expect(gate()?.textContent).toContain('Caps Lock is on');
    key(false);
    expect(gate()?.textContent).not.toContain('Caps Lock');

    press('Show the password');
    expect(field().type).toBe('text');
    press('Hide the password');
    expect(field().type).toBe('password');
  });
});

describe('carrying on without it', () => {
  it('leaves a band that says what does not happen, with the way back in', async () => {
    await open();
    press('Carry on without it');
    await settle();
    expect(gate()).toBeNull();
    expect(band()?.textContent).toContain(
      'The vault is locked: devices cannot be logged in to, SNMP is not read, 1 notification channel sends nothing (1 notice waits), 1 log forwarder sends nothing, and the assistant takes no message.',
    );
    expect(useCommands.getState().commands['vault.unlock']).toBeDefined();

    press('Unlock…');
    expect(gate()).not.toBeNull();
  });

  it('gives the focus back to the button that asked when the question is closed again', async () => {
    await open();
    press('Carry on without it');
    const unlock = [...document.querySelectorAll('button')].find((each) => each.textContent?.trim() === 'Unlock…');
    act(() => unlock?.focus());
    press('Unlock…');
    expect(document.activeElement).toBe(field());
    press('Carry on without it');
    expect(unlock?.isConnected).toBe(true);
    expect(document.activeElement).toBe(unlock);
  });

  it('has no button that does nothing: it says so when the vault was opened meanwhile', async () => {
    await open();
    press('Carry on without it');
    await become('unlocked', 2_000);
    expect(useToasts.getState().toasts).toEqual([]);
    // Beside the result of a test that was made before.
    act(() => openVaultGate());
    await settle();
    expect(gate()).toBeNull();
    expect(useToasts.getState().toasts.map((item) => item.title)).toEqual(['The vault is unlocked already']);

    // And it is no answer to keep: the next locking is asked about, and nothing more is said of this.
    await become('locked', 3_000);
    expect(gate()).not.toBeNull();
    expect(useToasts.getState().toasts).toHaveLength(1);
  });

  it('is an answer about this locking: a reload does not ask again, the next locking does', async () => {
    await open();
    press('Carry on without it');
    act(() => root?.unmount());
    // What a reload finds.
    const kept = sessionStorage.getItem('nocturne.vault.carried-on');
    expect(kept).toBe('1000');
    useVaultGate.setState({ carriedOn: Number(kept) });
    await open();
    expect(gate()).toBeNull();
    expect(band()).toBeDefined();

    // Unlocked on another screen: nothing is left of it on this one.
    await become('unlocked', 2_000);
    expect(band()).toBeUndefined();
    expect(gate()).toBeNull();
    expect(useCommands.getState().commands['vault.unlock']).toBeUndefined();

    await become('locked', 3_000);
    expect(gate()).not.toBeNull();
  });

  it('is taken back when somebody clicks on what the desktop said about the locked vault', async () => {
    await open();
    press('Carry on without it');
    expect(gate()).toBeNull();
    for (const listener of engine.listeners.get('shell.ask_for_password') ?? []) {
      act(() => listener({ topic: 'shell.ask_for_password', payload: {}, at: 0 }));
    }
    expect(gate()?.textContent).toContain('Unlock Nocturne');
    expect(document.activeElement).toBe(field());
  });

  it('has every page read again what it could not read, wherever the vault was opened', async () => {
    engine.answers['config.latest'] = () => {
      if (vault.state === 'locked') throw new RpcError('unauthorized', 'the vault is locked');
      return 'hostname CORE-SW1';
    };
    await open();
    const page = () => document.querySelector('article')?.textContent;
    expect(page()).toBe('the vault is locked');
    await become('unlocked', 2_000);
    expect(gate()).toBeNull();
    expect(page()).toBe('hostname CORE-SW1');
  });
});

describe('an alert that is ringing behind the question', () => {
  it('is named in the question, with the way to it', async () => {
    engine.answers['alerts.list'] = () => [
      alert({ id: 'a3', severity: 'high', title: 'Interface down', device: 'EDGE-1' }),
      alert({ id: 'a2' }),
      alert({ id: 'a1', title: 'Muted', muted_by_maintenance: true }),
      alert({ id: 'a0', title: 'Put off', snoozed_until: Date.now() + 60_000 }),
    ];
    await open();
    const ringing = gate()?.querySelector('[role="alert"]')?.textContent;
    expect(ringing).toContain('Critical alert: Device down, CORE-SW1, and 1 more alert');

    press('Show');
    expect(path).toBe('/monitoring/alerts');
    expect(gate()).toBeNull();
    expect(band()).toBeDefined();
  });

  it('is not invented when nothing rings', async () => {
    await open();
    expect(gate()?.querySelector('[role="alert"]')).toBeNull();
  });
});
