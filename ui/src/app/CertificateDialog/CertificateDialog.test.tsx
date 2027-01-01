// @vitest-environment happy-dom
/**
 * Judging a refused certificate, as far as a DOM without an engine can show.
 * `tests/device-logins.spec.ts` meets a device that changes its certificate.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { INVALIDATION_WINDOW_MS } from '@/api/hooks';
import { createQueryClient } from '@/api/queryClient';
import type { RefusedCertificate } from '@/api/types/core';
import { useHostKeyQuestions } from '@/app/HostKeyDialog';
import { useToasts } from '@/design/Toast';
import { CertificateDialog, lookAtCertificate } from '.';
import { useCertificateQuestions } from './asked';
import { isFingerprintIn } from './CertificateDialog';

const engine = vi.hoisted(() => ({
  answers: {} as Record<string, (params: never) => unknown>,
  calls: [] as { method: string; params: unknown }[],
  listeners: new Map<string, Set<(event: unknown) => void>>(),
}));

vi.mock('@/api/client', () => ({
  rpc: async (method: string, params: unknown) => {
    engine.calls.push({ method, params });
    const answer = engine.answers[method];
    if (!answer) throw new RpcError('unknown_method', `unknown method: ${method}`);
    return answer(params as never);
  },
  subscribe: (topic: string, handler: (event: unknown) => void) => {
    const listeners = engine.listeners.get(topic) ?? new Set();
    listeners.add(handler);
    engine.listeners.set(topic, listeners);
    return () => listeners.delete(handler);
  },
}));

const sha = (pair: string) => Array.from({ length: 32 }, () => pair).join(':');

function certificate(device_id: string, pair: string): RefusedCertificate {
  return {
    device_id,
    port: 443,
    known: { device_id, port: 443, sha256: sha('A0'), subject: 'CN=camera', until: null, first_seen: 1_000 },
    presented: { sha256: sha(pair), subject: 'CN=camera', issuer: 'CN=camera', until: 1_900_000_000_000 },
    since: 2_000,
    at: 3_000,
  };
}

let refused: RefusedCertificate[];
let root: Root;
let client: QueryClient;

async function settle(ms = INVALIDATION_WINDOW_MS + 20): Promise<void> {
  const pause = (time: number) => new Promise<void>((resolve) => setTimeout(resolve, time));
  await act(() => pause(ms));
  for (let quiet = 0; quiet < 3; ) {
    await act(() => pause(0));
    quiet = client.isFetching() + client.isMutating() > 0 ? 0 : quiet + 1;
  }
}

async function publish(topic: string): Promise<void> {
  for (const listener of engine.listeners.get(topic) ?? []) act(() => listener({ topic, payload: {}, at: 0 }));
  await settle();
}

async function meet(row: RefusedCertificate): Promise<void> {
  refused = [row, ...refused.filter((entry) => entry.device_id !== row.device_id)];
  await publish('connect.certificate_changed');
}

async function open(): Promise<void> {
  const host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  client = createQueryClient();
  act(() =>
    root.render(
      <MemoryRouter>
        <QueryClientProvider client={client}>
          <CertificateDialog />
        </QueryClientProvider>
      </MemoryRouter>,
    ),
  );
  await settle();
}

const dialog = () => document.querySelector<HTMLElement>('[role="dialog"]');
const title = () => dialog()?.querySelector('h2')?.textContent;
const button = (name: string) =>
  [...document.querySelectorAll('button')].find((entry) => entry.textContent?.trim() === name) as HTMLButtonElement;
const press = (name: string) => act(() => button(name).click());
const trusted = () => engine.calls.filter(({ method }) => method === 'certificates.trust').map(({ params }) => params);

function type(text: string): void {
  const input = dialog()?.querySelector('input');
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
  act(() => {
    setter?.call(input, text);
    input?.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  refused = [];
  engine.calls = [];
  engine.answers = {
    'app.methods': () => ['certificates.refused'],
    'vault.state': () => ({ state: 'open', since: 0 }),
    'certificates.refused': () => refused,
    'devices.get': ({ id }: { id: string }) => ({ id, name: `Camera ${id}` }),
    'certificates.trust': ({ device_id }: { device_id: string }) => {
      refused = refused.filter((entry) => entry.device_id !== device_id);
      return {};
    },
  };
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  useCertificateQuestions.setState({ asked: [], kept: {}, sought: null });
  useHostKeyQuestions.setState({ asked: [] });
});

afterEach(() => {
  act(() => root.unmount());
  document.body.replaceChildren();
  sessionStorage.clear();
  engine.listeners.clear();
});

it('asks at once, names the device, and Enter is the safe answer', async () => {
  await open();
  expect(dialog()).toBeNull();
  await meet(certificate('7', 'B1'));
  expect(title()).toBe('Camera 7 shows another certificate than before');
  expect(document.activeElement).toBe(button('Keep refusing'));
  expect(dialog()?.textContent).toContain(sha('A0'));
  expect(dialog()?.textContent).toContain(sha('B1'));
  press('Keep refusing');
  expect(dialog()).toBeNull();
  expect(trusted()).toEqual([]);

  // The next reading meets it again. That is no new question; another certificate is.
  await meet(certificate('7', 'B1'));
  expect(dialog()).toBeNull();
  await meet(certificate('7', 'C2'));
  expect(dialog()).not.toBeNull();
});

it('trusts only by the name of the device, and exactly the certificate that was shown', async () => {
  await open();
  await meet(certificate('7', 'B1'));
  const trust = () => button('Trust the new certificate');
  expect(trust().disabled).toBe(true);
  type('Camera 8');
  expect(trust().disabled).toBe(true);
  type('Camera 7');
  expect(trust().disabled).toBe(false);

  // It shows yet another one: what was typed was typed about the one before.
  await meet(certificate('7', 'C2'));
  expect(trust().disabled).toBe(true);
  type('Camera 7');
  press('Trust the new certificate');
  await settle();
  expect(trusted()).toEqual([{ device_id: '7', port: 443, sha256: sha('C2') }]);
  expect(dialog()).toBeNull();
});

it('waits behind a question about a host key', async () => {
  useHostKeyQuestions.setState({ asked: ['192.0.2.1 22'] });
  await open();
  await meet(certificate('7', 'B1'));
  expect(dialog()).toBeNull();
  act(() => useHostKeyQuestions.setState({ asked: [] }));
  expect(dialog()).not.toBeNull();
});

it('is shown to whoever asks for it, and says so when it is over', async () => {
  await open();
  await meet(certificate('7', 'B1'));
  press('Keep refusing');
  act(() => lookAtCertificate({ device_id: '7', port: 443 }));
  expect(dialog()).not.toBeNull();
  press('Keep refusing');

  refused = [];
  await publish('certificates.changed');
  act(() => lookAtCertificate({ device_id: '7', port: 443 }));
  await settle();
  expect(dialog()).toBeNull();
  expect(useToasts.getState().toasts.map((entry) => entry.title)).toEqual(['That certificate is not refused any more']);
});

it('takes one device after the other, and the way out of many', async () => {
  await open();
  for (const id of ['7', '8', '9']) await meet(certificate(id, 'B1'));
  expect(button('2 more devices wait: see all')).toBeDefined();
  press('2 more devices wait: see all');
  expect(dialog()).toBeNull();
  expect(useToasts.getState().history.map((entry) => entry.title)).toEqual([
    '3 devices are refused over their certificates',
  ]);
});

it('compares whole fingerprints, however a browser writes them', () => {
  expect(isFingerprintIn('', sha('B1'))).toBeNull();
  expect(isFingerprintIn(sha('b1').replaceAll(':', ' '), sha('B1'))).toBe(true);
  expect(isFingerprintIn(`SHA-256 Fingerprint\n${'b1'.repeat(32)}`, sha('B1'))).toBe(true);
  // One that begins the same proves nothing.
  expect(isFingerprintIn('B1:B1:B1:B1', sha('B1'))).toBe(false);
});
