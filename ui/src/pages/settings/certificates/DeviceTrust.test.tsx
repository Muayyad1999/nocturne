// @vitest-environment happy-dom
/**
 * The logins and certificates of devices, without an engine: what is tried
 * and when, and what is offered where a try was stopped.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { LoginState, LoginTried } from '@/api/types/core';
import { ConfirmHost } from '@/design/Dialog';
import { useToasts } from '@/design/Toast';
import { login } from './login.fixture';

const engine = vi.hoisted(() => ({
  answers: {} as Record<string, (params: never) => unknown>,
  calls: [] as { method: string; params: unknown }[],
}));

vi.mock('@/api/client', () => ({
  rpc: async (method: string, params: unknown) => {
    engine.calls.push({ method, params });
    const answer = engine.answers[method];
    if (!answer) throw new RpcError('unknown_method', `unknown method: ${method}`);
    return answer(params as never);
  },
  subscribe: () => () => undefined,
}));
// Rows are drawn by the height of the window, and here nothing has one.
vi.mock('@tanstack/react-virtual', () => ({
  useVirtualizer: ({ count }: { count: number }) => ({
    getVirtualItems: () => Array.from({ length: count }, (_, index) => ({ index, key: index, start: index * 28, size: 28, end: index * 28 + 28 })),
    getTotalSize: () => count * 28,
    scrollToIndex: () => undefined,
    measure: () => undefined,
    measureElement: () => undefined,
  }),
}));

const { DeviceTrust } = await import('./DeviceTrust');

let logins: LoginState[];
let root: Root;
let client: QueryClient;

async function settle(): Promise<void> {
  const pause = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));
  await act(() => pause(20));
  for (let quiet = 0; quiet < 3; ) {
    await act(() => pause(0));
    quiet = client.isFetching() + client.isMutating() > 0 ? 0 : quiet + 1;
  }
}

async function open(): Promise<void> {
  const host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  client = createQueryClient();
  client.setDefaultOptions({ queries: { retry: false } });
  act(() =>
    root.render(
      <MemoryRouter>
        <QueryClientProvider client={client}>
          <DeviceTrust />
          <ConfirmHost />
        </QueryClientProvider>
      </MemoryRouter>,
    ),
  );
  await settle();
}

const buttons = () => [...document.querySelectorAll('button')];
const button = (name: string) => buttons().find((entry) => (entry.getAttribute('aria-label') ?? entry.textContent)?.trim() === name);
async function press(name: string): Promise<void> {
  const found = button(name);
  if (!found) throw new Error(`no button "${name}" among ${buttons().map((entry) => entry.textContent).join(' | ')}`);
  act(() => found.click());
  await settle();
}
const drawer = () => document.querySelector<HTMLElement>('[role="dialog"]');
const tried = () => engine.calls.filter(({ method }) => method === 'logins.try').map(({ params }) => params);
const called = (method: string) => engine.calls.filter((call) => call.method === method).map(({ params }) => params);

function fill(label: string, text: string): void {
  const field = [...document.querySelectorAll('label')].find((entry) => entry.textContent?.startsWith(label));
  const input = document.getElementById(field?.getAttribute('for') ?? '') as HTMLInputElement | HTMLSelectElement;
  const kind = input instanceof HTMLSelectElement ? HTMLSelectElement : HTMLInputElement;
  act(() => {
    Object.getOwnPropertyDescriptor(kind.prototype, 'value')?.set?.call(input, text);
    input.dispatchEvent(new Event(input instanceof HTMLSelectElement ? 'change' : 'input', { bubbles: true }));
  });
}

const worked = (patch: Partial<LoginTried> = {}): LoginTried => ({
  ended: 'worked',
  why: null,
  way: 'web',
  reached: { tls: true, port: 443 },
  certificate: null,
  state: [],
  ...patch,
});
const stop = (reason: string, message = 'for a reason') => () => {
  throw new RpcError('conflict', message, { reason, device_id: 'd1', port: 443 });
};

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  logins = [login()];
  engine.calls = [];
  engine.answers = {
    'app.methods': () => ['logins.state', 'certificates.refused'],
    'vault.state': () => ({ state: 'open', since: 0 }),
    'devices.list': () => [{ id: 'd1', name: 'Gate', address: '192.0.2.14', credential_id: 'c1' }],
    'credentials.list': () => [{ id: 'c1', name: 'Cameras', username: 'guard', has_password: true }],
    'logins.state': () => logins,
    'logins.try': () => worked(),
    'logins.forget': () => logins,
    'logins.allow': () => logins,
    'certificates.list': () => [],
    'certificates.refused': () => [],
  };
  useToasts.setState({ toasts: [], history: [], unread: 0 });
});

afterEach(() => {
  act(() => root.unmount());
  document.body.replaceChildren();
  localStorage.clear();
});

it('shows a refused login and how close it is to a lock, and tries nothing by being looked at', async () => {
  await open();
  expect(document.body.textContent).toContain('Refused or locked');
  expect(document.body.textContent).toContain('1 of 3 assumed');
  await press('Look at it… Gate, Cameras');
  expect(drawer()?.textContent).toContain('Nothing signs in with it by itself.');
  expect(drawer()?.textContent).toContain('The manual says 5');
  expect(tried()).toEqual([]);
});

it('lifts the stop on a word, and tries a login once for each press', async () => {
  await open();
  await press('Look at it… Gate, Cameras');
  await press('Use it by itself again');
  expect(called('logins.forget')).toEqual([{ device_id: 'd1' }]);
  expect(tried()).toEqual([]);

  let answer = (_: LoginTried) => undefined as void;
  engine.answers['logins.try'] = () => new Promise((resolve) => (answer = resolve));
  const form = drawer()?.querySelector('form');
  act(() => button('Try it')?.click());
  // Somebody impatient.
  act(() => button('Try it')?.click());
  act(() => void form?.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })));
  await act(() => new Promise<void>((resolve) => setTimeout(resolve, 20)));
  await act(async () => answer(worked()));
  await settle();
  expect(tried()).toEqual([{ device_id: 'd1', credential_id: 'c1' }]);
  expect(drawer()?.textContent).toContain('The login works');
});

it('keeps a typed login nowhere, not even behind the closed drawer', async () => {
  await open();
  await press('Look at it… Gate, Cameras');
  fill('Login', '');
  expect(button('Try it')?.disabled).toBe(true);
  fill('User name', 'guard');
  fill('Password', 'not-a-real-one');
  await press('Try it');
  expect(tried()).toEqual([{ device_id: 'd1', username: 'guard', password: 'not-a-real-one' }]);
  expect(drawer()?.textContent).toContain('It was not kept.');

  await press('Close');
  await press('Look at it… Gate, Cameras');
  fill('Login', '');
  expect(drawer()?.querySelector<HTMLInputElement>('input[type="password"]')?.value).toBe('');
  expect(drawer()?.textContent).not.toContain('The login works');
});

it('asks over HTTP only when somebody says so', async () => {
  engine.answers['logins.try'] = (({ http }: { http?: boolean }) =>
    http ? worked({ reached: { tls: false, port: 80 } }) : stop('no_https', 'It does not answer over HTTPS.')()) as never;
  await open();
  await press('Look at it… Gate, Cameras');
  await press('Try it');
  expect(drawer()?.textContent).toContain('The login was not sent');
  expect(drawer()?.textContent).toContain('It does not answer over HTTPS.');
  expect(tried()).toHaveLength(1);
  await press('Ask over HTTP');
  expect(tried()[1]).toEqual({ device_id: 'd1', credential_id: 'c1', http: true });
  expect(drawer()?.textContent).toContain('HTTP in clear, port 80');
});

it('does not say that nothing was sent when that is not known', async () => {
  engine.answers['logins.try'] = stop('no_answer', 'It said nothing.');
  await open();
  await press('Look at it… Gate, Cameras');
  await press('Try it');
  expect(drawer()?.textContent).toContain('Whether the login works is not known');
  expect(drawer()?.textContent).not.toContain('not sent');
});

it('sends the password itself only after a yes for this device, which keeps what was agreed before', async () => {
  let allowed = false;
  engine.answers['logins.allow'] = (() => ((allowed = true), logins)) as never;
  engine.answers['logins.try'] = (({ http }: { http?: boolean }) =>
    !http ? stop('no_https')() : allowed ? worked() : stop('only_basic')()) as never;
  await open();
  await press('Look at it… Gate, Cameras');
  await press('Try it');
  await press('Ask over HTTP');
  expect(called('logins.allow')).toEqual([]);
  await press('Allow it for this device, and try');
  expect(called('logins.allow')).toEqual([{ device_id: 'd1', basic: true }]);
  expect(tried().at(-1)).toEqual({ device_id: 'd1', credential_id: 'c1', http: true });
});

it('asks whether this is the device before its login goes to another address', async () => {
  engine.answers['logins.try'] = (({ this_one }: { this_one?: boolean }) => (this_one ? worked() : stop('other_device')())) as never;
  await open();
  await press('Look at it… Gate, Cameras');
  await press('Try it');
  await press('This is Gate: try it');
  expect(tried().at(-1)).toEqual({ device_id: 'd1', credential_id: 'c1', this_one: true });
});

it('offers no try that could lock the login, and begins the count anew only where somebody was at the device', async () => {
  const lock = { enabled: true, tries: 3, minutes: null, forgets_s: 0, read_at: 0 };
  logins = [login({ may_try: false, again_at: null, lock, lock_from: 'device', tries: 2, tries_left: 1 })];
  await open();
  await press('Look at it… Gate, Cameras');
  expect(button('Try it')?.disabled).toBe(true);
  expect(drawer()?.textContent).toContain('once it was unlocked at the device');
  await press('It was unlocked there…');
  expect(called('logins.forget')).toEqual([]);
  await press('Yes, it was unlocked');
  expect(called('logins.forget')).toEqual([{ device_id: 'd1', unlocked: true }]);
});

it('uses forty stopped logins again with one press, after saying what that can cost', async () => {
  logins = ['d1', 'd2', 'd2', 'd3'].map((device_id, index) =>
    login({ device_id, list: index === 2 ? 'onvif' : 'device', stopped: device_id !== 'd3' }),
  );
  await open();
  await press('Use all 2 again…');
  expect(called('logins.forget')).toEqual([]);
  expect(document.body.textContent).toContain('never the last before the lock');
  await press('Use them again');
  expect(called('logins.forget')).toEqual([{ device_ids: ['d1', 'd2'] }]);
  expect(tried()).toEqual([]);
});

it('does not ask over HTTP at the port of HTTPS', async () => {
  engine.answers['logins.try'] = (({ http }: { http?: boolean }) => (http ? worked() : stop('no_https')())) as never;
  await open();
  await press('Look at it… Gate, Cameras');
  for (const [typed, offered, asked] of [['443', 'Ask over HTTP', undefined], ['8080', 'Ask over HTTP at port 8080', 8080]] as const) {
    fill('Port', typed);
    await press('Try it');
    await press(offered);
    expect((tried().at(-1) as { port?: number }).port).toBe(asked);
  }
});

it('says that it could not read them rather than that there are none', async () => {
  for (const method of ['logins.state', 'certificates.list', 'certificates.refused']) engine.answers[method] = stop('x', 'the disk is gone');
  await open();
  expect(document.body.textContent).toContain('The logins could not be read');
  expect(document.body.textContent).toContain('The certificates could not be read');
  expect(document.body.textContent).toContain('Whether a certificate is refused could not be read');
  expect(document.body.textContent).not.toContain('No login yet');
});

it('marks the certificate that is refused, and forgets one only after asking', async () => {
  const known = { device_id: 'd1', port: 443, sha256: 'A0:B1', subject: 'CN=x', until: null, first_seen: 1 };
  engine.answers['certificates.list'] = () => [known, { ...known, port: 8443 }];
  engine.answers['certificates.refused'] = () => [{ ...known, known, presented: { sha256: 'C2', subject: null, issuer: null, until: null }, since: 1, at: 1 }];
  engine.answers['certificates.forget'] = () => ({ forgotten: 1 });
  await open();
  const table = document.querySelector('[aria-label="Certificates of devices"]');
  expect(table?.textContent?.match(/Another one/g)).toHaveLength(1);
  expect(table?.textContent?.match(/The same/g)).toHaveLength(1);
  expect(button('Look at the certificate… Gate')).toBeDefined();
  // The one that is not refused is the second row: what needs somebody comes first.
  const actions = table?.querySelectorAll<HTMLElement>('[aria-label="Row actions"]')[1];
  act(() => actions?.click());
  await settle();
  const entry = [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((item) => item.textContent?.includes('Forget it…'));
  act(() => entry?.click());
  await settle();
  expect(called('certificates.forget')).toEqual([]);
  await press('Forget it');
  expect(called('certificates.forget')).toEqual([{ device_id: 'd1', port: 8443 }]);
});
