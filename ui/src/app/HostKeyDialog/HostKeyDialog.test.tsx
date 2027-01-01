// @vitest-environment happy-dom
/**
 * Judging a refused host key, as far as a DOM without an engine can show:
 * when it asks, what the safe answer is, and what exactly is trusted.
 * `tests/way-back-in.spec.ts` meets a real device whose key changed.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter, useLocation } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { INVALIDATION_WINDOW_MS } from '@/api/hooks';
import { createQueryClient } from '@/api/queryClient';
import type { HostKeyEvent, RefusedHostKey, VaultStatus } from '@/api/types/core';
import { VaultGate } from '@/app/VaultGate';
import { useVaultGate } from '@/app/VaultGate/gate';
import { useToasts } from '@/design/Toast';
import { HostKeyDialog, lookAtHostKey } from '.';
import { useHostKeyQuestions } from './asked';
import { GATHER_MS } from './HostKeyDialog';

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

let vault: VaultStatus;
let refused: RefusedHostKey[];

const pause = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

async function settle(ms = INVALIDATION_WINDOW_MS + 20): Promise<void> {
  await act(() => pause(ms));
  // What that set off may ask for more, and a busy machine takes its time.
  for (let quiet = 0; quiet < 3; ) {
    await act(() => pause(0));
    quiet = client.isFetching() + client.isMutating() > 0 ? 0 : quiet + 1;
  }
}

async function publish(topic: string, payload: unknown): Promise<void> {
  for (const listener of engine.listeners.get(topic) ?? []) act(() => listener({ topic, payload, at: 0 }));
  await settle();
}

/** A key that ends in this, so that two are told apart. */
const sha = (end: string) => `SHA256:vZ388R2E/DPiwEdX9Pv1hDnj+Qnp/Zk+W+sh3YG6s${end}`;

function key(name: string, end: string, patch: Partial<RefusedHostKey> = {}): RefusedHostKey {
  return {
    host: `${name.toLowerCase()}.example.net`,
    port: 22,
    known: { algorithm: 'ssh-ed25519', fingerprint: sha('00'), first_seen: 1_000 },
    presented: { algorithm: 'ssh-ed25519', fingerprint: sha(end), openssh: `ssh-ed25519 AAAA${end}` },
    since: 2_000,
    at: 3_000,
    devices: [{ id: name, name, command: 'show ip ssh' }],
    ...patch,
  };
}

/** An engine that refuses this key says so, and lists it. */
async function meet(row: RefusedHostKey): Promise<void> {
  refused = [row, ...refused.filter((entry) => entry.host !== row.host)];
  const { host, port, known, presented } = row;
  const event: HostKeyEvent = { host, port, known, presented };
  await publish(known ? 'connect.host_key_changed' : 'connect.host_key_unknown', event);
}

let root: Root | null = null;
let client: QueryClient;
let path = '';

function Where() {
  path = useLocation().pathname;
  return null;
}

async function open(): Promise<void> {
  const host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  client = createQueryClient();
  act(() =>
    root?.render(
      <MemoryRouter initialEntries={['/terminal']}>
        <QueryClientProvider client={client}>
          <Where />
          <HostKeyDialog />
          <VaultGate />
        </QueryClientProvider>
      </MemoryRouter>,
    ),
  );
  await settle();
}

const dialog = () => document.querySelector<HTMLElement>('[role="dialog"]');
const title = () => dialog()?.querySelector('h2')?.textContent;
const button = (name: string) =>
  [...document.querySelectorAll('button')].find((candidate) => candidate.textContent?.trim() === name) as HTMLButtonElement;
const press = (name: string) => act(() => button(name).click());
const toasts = () => useToasts.getState().toasts.map((item) => item.title);
const bell = () => useToasts.getState().history.map((item) => item.title);
const trusted = () => engine.calls.filter(({ method }) => method === 'hostkeys.trust').map(({ params }) => params);

function type(input: HTMLInputElement | HTMLTextAreaElement | null | undefined, text: string): void {
  if (!input) throw new Error('nothing to type into');
  const kind = input instanceof HTMLTextAreaElement ? HTMLTextAreaElement : HTMLInputElement;
  const setter = Object.getOwnPropertyDescriptor(kind.prototype, 'value')?.set;
  act(() => {
    setter?.call(input, text);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

const name = () => dialog()?.querySelector('input');

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vault = { state: 'open', since: 0 };
  refused = [];
  engine.calls = [];
  engine.answers = {
    'app.methods': () => ['hostkeys.refused', 'hostkeys.trust'],
    'vault.state': () => vault,
    'hostkeys.refused': () => refused,
    'hostkeys.trust': (params) => {
      const { host } = params as { host: string };
      refused = refused.filter((entry) => entry.host !== host);
      return { host, port: 22, algorithm: 'ssh-ed25519', fingerprint: sha('11'), first_seen: 0, last_seen: 0 };
    },
  };
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  useHostKeyQuestions.setState({ asked: [], kept: {}, sought: null });
  useVaultGate.setState({ carriedOn: null, sought: false });
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.replaceChildren();
  sessionStorage.clear();
  engine.listeners.clear();
});

describe('a host key that changed', () => {
  it('is a question at once, about this device, and Enter is the safe answer to it', async () => {
    await open();
    expect(dialog()).toBeNull();
    await meet(key('EDGE-1', '11'));
    expect(title()).toBe('EDGE-1 shows another key than before');
    expect(document.activeElement).toBe(button('Keep refusing'));

    // Both keys, whole: what is copied from the screen is the fingerprint.
    const shown = [...(dialog()?.querySelectorAll('section code') ?? [])].map((node) => node.textContent);
    expect(shown).toContain(sha('00'));
    expect(shown).toContain(sha('11'));
    expect(dialog()?.textContent).toContain('show ip ssh');

    press('Keep refusing');
    expect(dialog()).toBeNull();
    expect(trusted()).toEqual([]);
  });

  it('is trusted only by the name of the device, and only as the key that was shown', async () => {
    await open();
    await meet(key('EDGE-1', '11'));
    const trust = () => button('Trust the new key');
    expect(trust().disabled).toBe(true);
    type(name(), 'EDGE-2');
    expect(trust().disabled).toBe(true);
    type(name(), 'edge-1 ');
    expect(trust().disabled).toBe(false);

    press('Trust the new key');
    await settle();
    expect(trusted()).toEqual([
      { host: 'edge-1.example.net', port: 22, algorithm: 'ssh-ed25519', fingerprint: sha('11'), openssh: 'ssh-ed25519 AAAA11' },
    ]);
    expect(dialog()).toBeNull();
    expect(toasts()).toEqual(['The key of EDGE-1 is trusted. Nocturne connects to it again.']);
  });

  it('is not answered by a press beside it', async () => {
    await open();
    await meet(key('EDGE-1', '11'));
    act(() => document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })));
    expect(title()).toBe('EDGE-1 shows another key than before');
  });

  it('asks again from the start when the device shows yet another key meanwhile', async () => {
    await open();
    await meet(key('EDGE-1', '11'));
    type(name(), 'EDGE-1');
    expect(button('Trust the new key').disabled).toBe(false);
    await meet(key('EDGE-1', '22'));
    expect(dialog()?.textContent).toContain('s22');
    expect(name()?.value).toBe('');
    expect(button('Trust the new key').disabled).toBe(true);
  });

  it('is one question however often a poll meets it, and stays answered', async () => {
    await open();
    await meet(key('EDGE-1', '11'));
    await meet(key('EDGE-1', '11'));
    expect(document.querySelectorAll('[role="dialog"]')).toHaveLength(1);
    press('Keep refusing');
    await meet(key('EDGE-1', '11'));
    expect(dialog()).toBeNull();
    expect(bell()).toEqual(['EDGE-1 shows another key than before']);
    expect(toasts()).toEqual([]);

    // Another key is another question.
    await meet(key('EDGE-1', '22'));
    expect(title()).toBe('EDGE-1 shows another key than before');
    // And whoever goes to look at it is shown it, whatever they answered.
    press('Keep refusing');
    act(() => lookAtHostKey({ host: 'EDGE-1.example.net', port: 22 }));
    expect(title()).toBe('EDGE-1 shows another key than before');
  });

  it('is asked about again when another key was trusted since: what was refused then is as wrong now', async () => {
    await open();
    await meet(key('EDGE-1', '11'));
    press('Keep refusing');
    await meet(key('EDGE-1', '22'));
    type(name(), 'EDGE-1');
    press('Trust the new key');
    await settle();
    expect(dialog()).toBeNull();

    await meet(key('EDGE-1', '11', { known: { algorithm: 'ssh-ed25519', fingerprint: sha('22'), first_seen: 4_000 } }));
    expect(title()).toBe('EDGE-1 shows another key than before');
  });

  it('is not behind a button that does nothing once it is settled', async () => {
    await open();
    await meet(key('EDGE-1', '11'));
    press('Keep refusing');
    refused = [];
    await publish('hostkeys.changed', { host: 'edge-1.example.net', port: 22, decided: true });
    expect(toasts()).toEqual([]);
    // Beside the result of a test that was made before.
    act(() => lookAtHostKey({ host: 'edge-1.example.net', port: 22 }));
    await settle();
    expect(dialog()).toBeNull();
    expect(toasts()).toEqual(['No key of edge-1.example.net is refused any more']);
  });

  it('is asked about by a window that is opened after it was refused, unless it was left there', async () => {
    refused = [key('EDGE-1', '11'), key('SW-7', '77', { known: undefined })];
    await open();
    expect(title()).toBe('EDGE-1 shows another key than before');
    // One that nobody has confirmed is every new device's, and waits in its list.
    expect(button('1 more host waits: see all')).toBeUndefined();
    press('Keep refusing');

    // The same window, loaded anew: what a reload finds is what is left of it.
    act(() => root?.unmount());
    const kept = JSON.parse(sessionStorage.getItem('nocturne.hostkeys.kept') ?? '{}') as Record<string, string>;
    expect(kept).toEqual({ 'edge-1.example.net 22': `${sha('11')} instead of ${sha('00')}` });
    useHostKeyQuestions.setState({ asked: [], kept });
    await open();
    expect(dialog()).toBeNull();
    expect(toasts()).toEqual([]);
  });

  it('closes by itself when somebody has judged it elsewhere', async () => {
    await open();
    await meet(key('EDGE-1', '11'));
    refused = [];
    await publish('hostkeys.changed', { host: 'edge-1.example.net', port: 22, decided: true });
    await settle();
    expect(dialog()).toBeNull();
    expect(useHostKeyQuestions.getState().asked).toEqual([]);
  });

  it('says why it was not trusted, and stays', async () => {
    engine.answers['hostkeys.trust'] = () => {
      throw new RpcError('internal', 'the disk is full');
    };
    await open();
    await meet(key('EDGE-1', '11'));
    type(name(), 'EDGE-1');
    press('Trust the new key');
    await settle();
    expect(dialog()?.textContent).toContain('the disk is full');
    expect(name()?.value).toBe('EDGE-1');
  });

  it('takes one host after the other, and the way out of a long row of them', async () => {
    await open();
    await meet(key('EDGE-1', '11'));
    await meet(key('EDGE-2', '22'));
    await meet(key('EDGE-3', '33'));
    expect(title()).toBe('EDGE-1 shows another key than before');
    press('Keep refusing');
    expect(title()).toBe('EDGE-2 shows another key than before');
    press('1 more host waits: see all');
    expect(dialog()).toBeNull();
    expect(path).toBe('/settings/security');
    expect(bell()).toEqual(['2 hosts are refused over their keys', 'EDGE-1 shows another key than before']);
    await meet(key('EDGE-3', '33'));
    expect(dialog()).toBeNull();
  });

  it('waits until the master password has been asked for', async () => {
    vault = { state: 'locked', since: 5_000 };
    await open();
    await meet(key('EDGE-1', '11'));
    expect(title()).toBe('Unlock Nocturne');
    expect(document.querySelectorAll('[role="dialog"]')).toHaveLength(1);
    vault = { state: 'unlocked', since: 6_000 };
    await publish('vault.changed', vault);
    await settle();
    expect(title()).toBe('EDGE-1 shows another key than before');
  });

  it('is only mentioned when checking is switched off: it has been accepted already', async () => {
    await open();
    await publish('connect.host_key_changed', { ...key('EDGE-1', '11'), accepted: true });
    expect(dialog()).toBeNull();
    expect(toasts()).toEqual(['edge-1.example.net shows another host key than before']);
  });
});

describe('a key nobody has confirmed', () => {
  it('is a toast that names the device, and leads to the question', async () => {
    await open();
    await meet(key('SW-7', '77', { known: undefined }));
    expect(dialog()).toBeNull();
    await settle(GATHER_MS);
    expect(toasts()).toEqual(['SW-7 showed a key nobody has confirmed']);

    act(() => useToasts.getState().toasts[0]?.action?.onSelect());
    await settle();
    expect(title()).toBe('SW-7 shows a key nobody has confirmed');
    type(name(), 'SW-7');
    press('Trust this key');
    await settle();
    expect(trusted()).toMatchObject([{ host: 'sw-7.example.net', fingerprint: sha('77') }]);
  });

  it('is no toast any more once the question is on the screen, whatever led to it', async () => {
    await open();
    await meet(key('SW-7', '77', { known: undefined }));
    await settle(GATHER_MS);
    expect(toasts()).toHaveLength(1);
    // From the list of refused keys, and not from the toast.
    act(() => lookAtHostKey({ host: 'sw-7.example.net', port: 22 }));
    await settle();
    expect(title()).toBe('SW-7 shows a key nobody has confirmed');
    expect(toasts()).toEqual([]);
  });

  it('is not said to somebody who is looking at it', async () => {
    await open();
    await meet(key('SW-7', '77', { known: undefined }));
    act(() => lookAtHostKey({ host: 'sw-7.example.net', port: 22 }));
    await settle(GATHER_MS);
    expect(title()).toBe('SW-7 shows a key nobody has confirmed');
    expect(toasts()).toEqual([]);
  });

  it('is mentioned once, and fifty at once are one toast', async () => {
    await open();
    for (const [name, end] of [['SW-1', '1a'], ['SW-2', '2a'], ['SW-3', '3a'], ['SW-1', '1a']] as const) {
      await meet(key(name, end, { known: undefined }));
    }
    await settle(GATHER_MS);
    expect(toasts()).toEqual(['3 hosts showed keys nobody has confirmed']);
    await meet(key('SW-1', '1a', { known: undefined }));
    await settle(GATHER_MS);
    expect(toasts()).toHaveLength(1);
    act(() => useToasts.getState().toasts[0]?.action?.onSelect());
    expect(path).toBe('/settings/security');
  });
});

describe('a key that was settled, and turns up again', () => {
  it('is said again under strict, after it was trusted and forgotten', async () => {
    await open();
    await meet(key('SW-7', '77', { known: undefined }));
    await settle(GATHER_MS);
    expect(toasts()).toHaveLength(1);
    refused = [];
    await publish('hostkeys.changed', { host: 'sw-7.example.net', port: 22, decided: true });
    await meet(key('SW-7', '77', { known: undefined }));
    await settle(GATHER_MS);
    expect(toasts()).toHaveLength(2);
  });
});

describe('what the device itself prints', () => {
  it('is compared with the key it showed', async () => {
    await open();
    await meet(key('EDGE-1', '11'));
    const verdict = () => dialog()?.querySelector('p[role="status"]')?.textContent;
    expect(verdict()).toBe('');
    type(dialog()?.querySelector('textarea'), `256 ${sha('11')} root@edge-1 (ED25519)`);
    expect(verdict()).toContain('The same key');
    type(dialog()?.querySelector('textarea'), `256 ${sha('99')} root@edge-1 (ED25519)`);
    expect(verdict()).toContain('This key is not in there');
    // Finding it is not trusting it.
    expect(button('Trust the new key').disabled).toBe(true);
  });
});

describe('an engine without it', () => {
  it('is not asked for refused keys', async () => {
    engine.answers['app.methods'] = () => ['hostkeys.list'];
    await open();
    expect(engine.calls.map(({ method }) => method)).not.toContain('hostkeys.refused');
  });
});
