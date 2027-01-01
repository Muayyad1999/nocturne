// @vitest-environment happy-dom
/**
 * A run whose answers hold secrets, on the screen: hidden until somebody asks,
 * read in clear once for one look, and never taken for something that can be
 * sent. What the engine hides and what it writes to the audit trail is
 * `nocturne-automation`'s to test.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { INVALIDATION_WINDOW_MS } from '@/api/hooks';
import { createQueryClient } from '@/api/queryClient';
import type { Comparison, RunDetail } from '@/api/types/automation';
import { ConfirmHost } from '@/design/Dialog';
import { useReveal } from '@/pages/config/reveal';
import { RunView } from './RunView';
import { canBeSent, secretsSentence } from './Secrets';

const engine = vi.hoisted(() => ({
  calls: [] as { method: string; params: Record<string, unknown> }[],
  answer: (_method: string, _params: Record<string, unknown>): unknown => null,
  listeners: new Map<string, Set<(event: unknown) => void>>(),
}));

vi.mock('@/api/client', () => ({
  rpc: async (method: string, params: Record<string, unknown> = {}) => {
    engine.calls.push({ method, params });
    return engine.answer(method, params);
  },
  subscribe: (topic: string, handler: (event: unknown) => void) => {
    const listeners = engine.listeners.get(topic) ?? new Set();
    listeners.add(handler);
    engine.listeners.set(topic, listeners);
    return () => listeners.delete(handler);
  },
}));

const LINE = 'snmp-server community';

function detail(redact: boolean, command: string): RunDetail {
  const value = redact ? '<secret:1>' : 'Cedar-Fallow-88';
  return {
    run: {
      id: 'r1',
      kind: 'commands',
      name: command,
      origin: 'user',
      job_id: 'j1',
      commands: [command],
      started_at: 1,
      finished_at: finished ? 2 : undefined,
      devices: 1,
      ok: 1,
      failed: 0,
      unreached: 0,
      skipped: 0,
      cancelled: false,
      dry_run: false,
      change_ids: [],
    },
    results: [
      {
        device_id: 'd1',
        name: 'SW1',
        state: 'ok',
        ok: true,
        elapsed_ms: 1,
        outputs: [{ command, output: `${LINE} ${value} RO`, elapsed_ms: 1, truncated: false }],
        steps: [],
      },
    ],
    redacted: redact,
    hidden: 1,
  };
}

function compared(redact: boolean, command: string): Comparison {
  const value = redact ? '<secret:1>' : 'Cedar-Fallow-88';
  return {
    command,
    devices: 2,
    missing: [],
    groups: [
      { devices: [{ device_id: 'd1', name: 'SW1' }], output: `${LINE} ${value} RO`, diff: [], hidden_differs: false },
      {
        devices: [{ device_id: 'd2', name: 'SW2' }],
        output: `${LINE} <secret:2> RO`,
        diff: [
          { op: '-', text: `${LINE} ${value} RO` },
          { op: '+', text: `${LINE} <secret:2> RO` },
        ],
        hidden_differs: redact,
      },
    ],
    ignored_patterns: [],
    redacted: redact,
  };
}

let command = 'show running-config';
let finished = true;
let host: HTMLElement;
let root: Root;
let client: QueryClient;

const settle = async () => {
  for (let turn = 0; turn < 5; turn += 1) await act(async () => await new Promise((done) => setTimeout(done, 0)));
};
const button = (name: RegExp) => {
  const found = [...document.querySelectorAll('button')].find((entry) => name.test(entry.textContent ?? ''));
  if (!found) throw new Error(`no button ${name} in ${document.body.textContent}`);
  return found;
};
const press = async (name: RegExp) => {
  act(() => button(name).click());
  await settle();
};
const inClear = (method: string) =>
  engine.calls.filter((call) => call.method === method && call.params.redact === false).length;
const say = async (topic: string) => {
  for (const listener of engine.listeners.get(topic) ?? []) listener({ topic, payload: {} });
  await act(async () => await new Promise((done) => setTimeout(done, INVALIDATION_WINDOW_MS + 20)));
  await settle();
};

beforeEach(async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  command = 'show running-config';
  finished = true;
  engine.calls.length = 0;
  engine.listeners.clear();
  useReveal.setState({ allowed: false });
  engine.answer = (method, params) => {
    const redact = params.redact !== false;
    if (method === 'runner.get') return detail(redact, command);
    if (method === 'runner.compare') return compared(redact, command);
    if (method === 'runner.search') return [];
    if (method === 'runner.export') {
      return { text: detail(redact, command).results[0]?.outputs[0]?.output, redacted: redact, hidden: 1 };
    }
    return [];
  };
  host = document.body.appendChild(document.createElement('div'));
  client = createQueryClient();
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  client.clear();
  document.body.replaceChildren();
  vi.unstubAllGlobals();
});

async function open() {
  act(() =>
    root.render(
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <RunView runId="r1" />
          <ConfirmHost />
        </MemoryRouter>
      </QueryClientProvider>,
    ),
  );
  await settle();
}

describe('a run with a secret in its answers', () => {
  it('opens hidden, says so, and draws what stands for the value as a marker', async () => {
    await open();
    expect(host.textContent).toContain('1 password, key or community in what the devices answered');
    expect(host.textContent).toContain('A hidden value is different');
    const markers = [...host.querySelectorAll('[title*="A secret was taken out here"]')];
    expect(markers.map((marker) => marker.textContent)).toContain('<secret:2>');
    expect(engine.calls.some((call) => call.params.redact === false)).toBe(false);
  });

  it('is shown in clear after the question, read once however much else happens', async () => {
    await open();
    await press(/^Show secrets/);
    expect(document.body.textContent).toContain('Show the secrets in what the devices answered?');
    expect(inClear('runner.get')).toBe(0);
    const dialog = document.querySelector('[role="alertdialog"], [role="dialog"]');
    act(() => [...(dialog?.querySelectorAll('button') ?? [])].find((b) => b.textContent === 'Show secrets')?.click());
    await settle();
    expect(host.textContent).toContain('Cedar-Fallow-88');
    expect(host.textContent).toContain('This was recorded in the audit trail.');

    // Each read in clear is an entry of the trail: another run that ends, or
    // a connection that came back, is no reason to make one.
    await say('automation.runs.changed');
    await act(async () => await client.invalidateQueries());
    await settle();
    expect(inClear('runner.get')).toBe(1);
    expect(inClear('runner.compare')).toBe(1);

    await press(/^Hide secrets/);
    expect(host.textContent).not.toContain('Cedar-Fallow-88');
    // And the value is gone from memory, not only from the screen.
    expect(JSON.stringify(client.getQueryCache().getAll().map((query) => query.state.data))).not.toContain('Cedar');
  });

  it('does not show anything when the question is answered with no', async () => {
    await open();
    await press(/^Show secrets/);
    await press(/^Cancel/);
    expect(engine.calls.some((call) => call.params.redact === false)).toBe(false);
  });

  it('offers its secrets when it is over, because what is read in clear is not read again', async () => {
    finished = false;
    await open();
    expect(host.textContent).toContain('1 password, key or community');
    expect(host.textContent).not.toContain('Show secrets');
    finished = true;
    await say('automation.runs.changed');
    expect(host.textContent).toContain('Show secrets');
  });

  it('cannot be sent again with a marker where its password was', async () => {
    command = 'show snmp community <secret:1>';
    await open();
    const again = button(/^Run again/) as HTMLButtonElement;
    expect(again.disabled).toBe(true);
    expect(again.title).toContain('Show the secrets to send it again');
  });
});

describe('the words', () => {
  it('count what is there and never call a hidden value shown', () => {
    expect(secretsSentence(true, 3)).toBe(
      '3 passwords, keys or communities in what the devices answered, each shown as a marker. The same marker is the same value. A value Nocturne does not recognise stays visible.',
    );
    expect(secretsSentence(false, 1)).toContain('in place, as the devices printed it.');
  });

  it('know a command that stands for another', () => {
    expect(canBeSent(['show version'])).toBe(true);
    expect(canBeSent(['show version', 'test aaa password <secret:2:weak>'])).toBe(false);
    expect(canBeSent(['test aaa password <hidden>'])).toBe(false);
  });
});
