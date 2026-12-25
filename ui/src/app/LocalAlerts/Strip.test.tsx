// @vitest-environment happy-dom
/**
 * The strip, the acknowledgement dialog and the live regions, rendered, over
 * a running screen whose engine, audio and timers are stand-ins. What is
 * asserted is what a person sees and what is sent: the alert named before
 * the first tone, nothing acknowledged without asking, no press honoured on a
 * line that just changed, and what a screen reader is told.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import type { Alert } from '@/api/types/monitor';
import { AckDialog, useAckTarget } from './AckDialog';
import { readSilenced } from './election';
import { firing, screenHarness, T0, type Harness } from './harness.fixture';
import { LiveRegions } from './LiveRegions';
import { useStrip } from './runtime';
import { Strip } from './Strip';

const engine = vi.hoisted(() => ({ calls: [] as { method: string; params: unknown }[] }));

vi.mock('@/api/client', () => ({
  rpc: async (method: string, params: unknown) => {
    engine.calls.push({ method, params });
    return {};
  },
  subscribe: () => () => {},
}));

let root: Root | null = null;
let host: HTMLElement | null = null;
let screen: Harness | null = null;

const strip = () => document.querySelector<HTMLElement>('section[aria-label="Alerts that need attention"]');

function button(name: string, within: ParentNode = document): HTMLButtonElement {
  const found = [...within.querySelectorAll('button')].find((candidate) => candidate.textContent?.trim() === name);
  if (!found) throw new Error(`no button "${name}" in: ${within instanceof HTMLElement ? within.textContent : 'the page'}`);
  return found;
}

async function startScreen(): Promise<Harness> {
  const started = screenHarness({ desktop: true, store: useStrip });
  screen = started;
  started.start();
  await act(() => vi.advanceTimersByTimeAsync(0));
  act(() =>
    root?.render(
      <QueryClientProvider client={createQueryClient()}>
        <MemoryRouter>
          <Strip runtime={started.runtime} />
          <AckDialog />
          <LiveRegions />
        </MemoryRouter>
      </QueryClientProvider>,
    ),
  );
  return started;
}

async function announce(alert: Alert, wait = 0): Promise<void> {
  act(() => screen?.announce(alert));
  await act(() => vi.advanceTimersByTimeAsync(wait));
}

function type(field: HTMLTextAreaElement, text: string): void {
  const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set;
  act(() => {
    setter?.call(field, text);
    field.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.useFakeTimers();
  vi.setSystemTime(T0);
  engine.calls = [];
  host = document.createElement('div');
  host.id = 'root';
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root?.unmount());
  screen?.runtime.dispose();
  screen = null;
  useAckTarget.setState({ alert: null });
  host?.remove();
  for (const node of [...document.body.childNodes]) node.remove();
  vi.useRealTimers();
});

describe('the strip', () => {
  it('the strip names the alert before the first tone', async () => {
    const started = await startScreen();
    expect(strip()).toBeNull();
    let seenAtFirstTone: string | null = null;
    started.audio.watchNotes(() => {
      seenAtFirstTone ??= strip()?.textContent ?? '';
    });

    await announce(firing({ title: 'Core switch is not answering', device: 'CORE-SW1', lab: true }), 2_000);
    expect(started.sirens()).toBe(1);
    expect(seenAtFirstTone).toContain('Core switch is not answering');
    expect(seenAtFirstTone).toContain('CORE-SW1');
    expect(seenAtFirstTone).toContain('Critical');
    expect(seenAtFirstTone).toContain('LAB');
    expect(strip()?.textContent).toContain('Rang here 1 of 10 times · just now');
  });

  it('acknowledging from the strip asks first and sends the note', async () => {
    await startScreen();
    const alert = firing({ title: 'Core switch is not answering' });
    await announce(alert, 1_000);

    act(() => button('Acknowledge…', strip()!).click());
    const dialog = () => document.querySelector('[role="dialog"]');
    expect(dialog()?.textContent).toContain('Core switch is not answering');
    expect(engine.calls).toEqual([]);

    // Escape and Cancel acknowledge nothing.
    act(() => void document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
    expect(dialog()).toBeNull();
    act(() => button('Acknowledge…', strip()!).click());
    act(() => button('Cancel', dialog()!).click());
    expect(dialog()).toBeNull();
    expect(engine.calls).toEqual([]);

    act(() => button('Acknowledge…', strip()!).click());
    type(dialog()!.querySelector('textarea')!, '  on it, replacing the PSU  ');
    await act(async () => {
      button('Acknowledge', dialog()!).click();
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(engine.calls).toEqual([{ method: 'alerts.ack', params: { id: alert.id, note: 'on it, replacing the PSU' } }]);
    expect(dialog()).toBeNull();
  });

  it('a press in the half second after the line changed does nothing', async () => {
    const started = await startScreen();
    const first = firing({ severity: 'high', title: 'Uplink errors' });
    await announce(first, 1_000);
    expect(strip()?.textContent).toContain('Uplink errors');

    // A worse alert takes the line just as the person presses where the old one was.
    const worse = firing({ severity: 'critical', title: 'Core switch is not answering' });
    await announce(worse);
    expect(strip()?.textContent).toContain('Core switch is not answering');
    act(() => button('Silence here', strip()!).click());
    act(() => button('Acknowledge…', strip()!).click());
    expect(readSilenced(started.storage)).toEqual({});
    expect(useAckTarget.getState().alert).toBeNull();

    await act(() => vi.advanceTimersByTimeAsync(600));
    act(() => button('Silence here', strip()!).click());
    expect(readSilenced(started.storage)).toEqual({ [worse.id]: 'silenced' });
    // The line now offers to take it off this screen, after its own half second.
    await act(() => vi.advanceTimersByTimeAsync(600));
    expect(button('Dismiss here', strip()!)).toBeTruthy();
  });

  it("critical lines are announced assertively with the strip's words and never the detail", async () => {
    await startScreen();
    const assertive = () => document.querySelector('[aria-live="assertive"]');
    const polite = () => document.querySelector('[aria-live="polite"]');
    // Rendered once, empty, before anything rings; no role a page's error search would find.
    expect(assertive()?.textContent).toBe('');
    expect(polite()?.textContent).toBe('');
    expect(assertive()?.getAttribute('role')).toBeNull();
    expect(assertive()?.getAttribute('aria-atomic')).toBe('true');

    await announce(
      firing({
        severity: 'critical',
        title: 'Core switch is not answering',
        device: 'CORE-SW1',
        detail: 'DETAIL-MARK: no reply from 10.9.9.9',
        instance: 'INSTANCE-MARK',
      }),
    );
    expect(assertive()?.textContent).toBe('Critical alert: Core switch is not answering, CORE-SW1');
    expect(polite()?.textContent).toBe('');
    expect(document.body.textContent).not.toContain('DETAIL-MARK');
    expect(document.body.textContent).not.toContain('INSTANCE-MARK');
    expect(document.querySelectorAll('[role="alert"]')).toHaveLength(0);

    await announce(firing({ severity: 'medium', title: 'Fan speed high', device: 'AS1' }));
    expect(polite()?.textContent).toBe('Medium alert: Fan speed high, AS1');
    expect(assertive()?.textContent).toBe('');
  });
});
