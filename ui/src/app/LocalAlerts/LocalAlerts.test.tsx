// @vitest-environment happy-dom
/**
 * Local alerts as the shell mounts them: the real component with the real
 * hooks, gate, status bar and stores of the page, over an engine that answers
 * from a table and a browser whose audio is a stand-in. The other tests give
 * the runtime its parts by hand; this one is about who gives them to it.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter, useLocation } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AppEvent } from '@/api/events';
import type { Alert } from '@/api/types/monitor';
import { fakeActivation, fakeAudio, fakeBroadcast, fakeSpeech, LOCAL_VOICE } from './fakes.fixture';
import { firing, quietAroundT0, screenChannel, T0 } from './harness.fixture';
import { DEFAULT_PREFS } from './prefs';

const engine = vi.hoisted(() => ({
  calls: [] as string[],
  /** What each method answers; an `Error` is refused with, and a method not named never answers. */
  answers: {} as Record<string, unknown>,
  handlers: new Set<{ topic: string; handler: (event: AppEvent) => void }>(),
}));

vi.mock('@/api/client', () => ({
  rpc: (method: string) => {
    engine.calls.push(method);
    const answer = engine.answers[method];
    if (answer === undefined) return new Promise(() => {});
    return answer instanceof Error ? Promise.reject(answer) : Promise.resolve(answer);
  },
  subscribe: (topic: string, handler: (event: AppEvent) => void) => {
    const entry = { topic, handler };
    engine.handlers.add(entry);
    return () => engine.handlers.delete(entry);
  },
}));

const METHODS = ['app.methods', 'notify.channels.list', 'alerts.list', 'alerts.ack'];

let root: Root | null = null;
let audio: ReturnType<typeof fakeAudio>;
let activation: ReturnType<typeof fakeActivation>;
let address = '';

function Address() {
  const { pathname, search } = useLocation();
  address = pathname + search;
  return null;
}

/** The page: every module of its own state is loaded afresh, as a page load does. */
async function openPage(transport: 'http' | 'tauri' = 'http') {
  vi.resetModules();
  const { useConnection } = await import('@/api/connection');
  useConnection.setState({ transport, state: 'online' });
  const { createQueryClient } = await import('@/api/queryClient');
  const { LocalAlerts } = await import('./LocalAlerts');
  const { StatusBar } = await import('@/app/StatusBar');
  const { useToasts } = await import('@/design/Toast/toasts');
  const { useCommands } = await import('@/app/CommandPalette/commands');
  const { getThisScreen, setThisScreen } = await import('./prefs');
  const { usePageHeaderStore } = await import('@/app/Header/pageHeader');
  usePageHeaderStore.setState({ pageTitle: 'Devices' });
  const host = document.createElement('div');
  host.id = 'root';
  document.body.append(host);
  root = createRoot(host);
  act(() =>
    root?.render(
      <QueryClientProvider client={createQueryClient()}>
        <MemoryRouter initialEntries={['/devices']}>
          <LocalAlerts />
          <StatusBar />
          <Address />
        </MemoryRouter>
      </QueryClientProvider>,
    ),
  );
  // `app.methods` answers, then what is asked because of it.
  await pass(10);
  await pass(10);
  return { useToasts, useCommands, getThisScreen, setThisScreen, useConnection };
}

const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

async function emit(topic: string, payload: unknown): Promise<void> {
  await act(async () => {
    for (const { topic: wanted, handler } of [...engine.handlers]) {
      if (wanted === topic || wanted === '*') handler({ topic, payload, at: Date.now() });
    }
    await vi.advanceTimersByTimeAsync(0);
  });
}
const announce = (alert: Alert) => emit('alerts.changed', { alert, notification: 'firing' });

const strip = () => document.querySelector('section[aria-label="Alerts that need attention"]');
const soundItem = () => [...document.querySelectorAll('footer button')].find((item) => /sound|muted|quiet/i.test(item.textContent ?? ''));

/** A mouse click, with every event a browser sends for one. */
async function click(target: Element): Promise<void> {
  await act(async () => {
    activation.use();
    target.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
    await vi.advanceTimersByTimeAsync(80);
    target.dispatchEvent(new PointerEvent('pointerup', { bubbles: true }));
    target.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, detail: 1 }));
    await vi.advanceTimersByTimeAsync(0);
  });
}

function visibility(state: DocumentVisibilityState): void {
  Object.defineProperty(document, 'visibilityState', { value: state, configurable: true });
  document.dispatchEvent(new Event('visibilitychange'));
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.useFakeTimers();
  vi.setSystemTime(T0);
  window.localStorage.clear();
  audio = fakeAudio({ allowed: true });
  activation = fakeActivation();
  vi.stubGlobal('AudioContext', audio.Context);
  vi.stubGlobal('BroadcastChannel', fakeBroadcast());
  Object.defineProperty(navigator, 'userActivation', { value: activation, configurable: true });
  engine.calls = [];
  engine.handlers.clear();
  engine.answers = { 'app.methods': METHODS, 'notify.channels.list': [screenChannel('builtin.screens')], 'alerts.list': [] };
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  for (const node of [...document.body.childNodes]) node.remove();
  visibility('visible');
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe('local alerts in the shell', () => {
  it('render nothing and ask for nothing until the build is known to have notification channels', async () => {
    for (const methods of [undefined, ['app.methods', 'devices.list']]) {
      engine.calls = [];
      engine.answers['app.methods'] = methods;
      await openPage();
      await announce(firing());
      await pass(5_000);
      expect(engine.calls).toEqual(['app.methods']);
      expect(strip()).toBeNull();
      expect(soundItem()).toBeUndefined();
      expect(document.querySelector('[aria-live]')).toBeNull();
      expect(audio.made).toHaveLength(0);
      act(() => root?.unmount());
      root = null;
    }
  });

  it('the click that turns sound on does not open the settings as well; the next one does', async () => {
    await openPage();
    expect(soundItem()?.textContent).toBe('Sound waits for a click');
    expect(audio.made).toHaveLength(0);
    await click(soundItem()!);
    expect(audio.made).toHaveLength(1);
    expect(soundItem()?.textContent).toBe('Sound on');
    expect(address).toBe('/devices');
    // A screen reader presses it with a click alone.
    const clickAlone = () => soundItem()!.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
    await act(async () => clickAlone());
    expect(address).toBe('/settings/screen');

    // The space bar turns sound on as it goes down, and clicks as it comes up; a screen reader's click does it alone.
    for (const key of [' ', null]) {
      act(() => root?.unmount());
      Object.assign(activation, { hasBeenActive: false, isActive: false });
      await openPage();
      expect(soundItem()?.textContent).toBe('Sound waits for a click');
      activation.use();
      if (key) soundItem()!.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));
      await pass(80);
      await act(async () => clickAlone());
      await pass(0);
      expect(soundItem()?.textContent).toBe('Sound on');
      expect(address).toBe('/devices');
    }
  });

  it('play what waited once "Turn on sound here" is pressed, also by a screen reader, which sends a click alone', async () => {
    await openPage();
    await announce(firing());
    await pass(3_000);
    const offer = () => [...(strip()?.querySelectorAll('button') ?? [])].find((found) => found.textContent === 'Turn on sound here');
    expect(audio.made).toHaveLength(0);
    activation.use();
    await act(async () => void offer()!.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true })));
    await pass(0);
    expect(audio.frequencies().slice(0, 2)).toEqual([960, 770]);
    expect(offer()).toBeUndefined();
    expect(strip()?.textContent).toContain('Rang here 1 of 10 times');
  });

  it('on a screen that asks to play without a click, say that this browser does not allow it', async () => {
    window.localStorage.setItem('nocturne.screen', JSON.stringify({ ...DEFAULT_PREFS, start_without_click: true }));
    audio = fakeAudio({ allowed: false });
    vi.stubGlobal('AudioContext', audio.Context);
    await openPage();
    await pass(2_000);
    expect(audio.made).toHaveLength(1);
    expect(soundItem()?.textContent).toBe('Sound waits for a click: this browser does not allow sound before a click here');
  });

  it('leave nothing listening on the window or the page once they are gone', async () => {
    let listening: { target: EventTarget; type: string; listener: unknown }[] = [];
    for (const target of [window, document] as EventTarget[]) {
      const [add, remove] = [target.addEventListener.bind(target), target.removeEventListener.bind(target)];
      const others = (type: string, listener: unknown) =>
        listening.filter((one) => one.target !== target || one.type !== type || one.listener !== listener);
      vi.spyOn(target, 'addEventListener').mockImplementation((type, listener, options) => {
        listening = [...others(type, listener), { target, type, listener }];
        add(type, listener, options);
      });
      vi.spyOn(target, 'removeEventListener').mockImplementation((type, listener, options) => {
        listening = others(type, listener);
        remove(type, listener, options);
      });
    }
    await openPage();
    await announce(firing());
    await click(document.body);
    expect(listening.map(({ type }) => type)).toContain('pointerdown');
    act(() => root?.unmount());
    root = null;
    // This screen's choices are the page's, and hear of a change in another tab for as long as it is open.
    expect(listening.map(({ type }) => type)).toEqual(['storage']);
  });

  it('an alert reaches the strip, the speakers, the voice, the bell and the tab, and stops at a choice made in the settings', async () => {
    const speech = fakeSpeech([LOCAL_VOICE]);
    vi.stubGlobal('speechSynthesis', speech.apis.synthesis);
    vi.stubGlobal('SpeechSynthesisUtterance', speech.apis.Utterance);
    engine.answers['notify.channels.list'] = [screenChannel('builtin.screens', {}, { speak: true })];
    const { useToasts, setThisScreen, getThisScreen } = await openPage();
    await click(document.body);
    const alert = firing({ title: 'Core switch is not answering', device: 'CORE-SW1', lab: true });
    await announce(alert);
    expect(strip()?.textContent).toContain('Core switch is not answering');
    expect(document.querySelector('[aria-live="assertive"]')?.textContent).toBe('Critical alert: Core switch is not answering, CORE-SW1 (lab)');
    expect(useToasts.getState()).toMatchObject({
      toasts: [],
      unread: 1,
      history: [{ tone: 'error', title: 'Critical alert: Core switch is not answering', description: 'CORE-SW1 (lab) · Device down' }],
    });
    await pass(2_000);
    expect(audio.frequencies().slice(0, 2)).toEqual([960, 770]);
    await pass(3_000);
    expect(speech.lines).toEqual(['Critical alert: Device down.']);

    // The page goes to the background: the tab carries a count and no name.
    expect(document.title).toBe('Devices · Nocturne');
    act(() => visibility('hidden'));
    expect(document.title).toBe('(!) 1 alert — Nocturne');
    act(() => visibility('visible'));
    expect(document.title).toBe('Devices · Nocturne');

    // What the settings write, the running screen follows.
    const rings = audio.frequencies().length;
    act(() => setThisScreen({ muted_until: 'manual' }));
    expect(soundItem()?.textContent).toBe('Muted');
    await pass(60_000);
    expect(strip()?.textContent).toContain('Muted on this screen');
    expect(audio.frequencies()).toHaveLength(rings);
    act(() => setThisScreen({ listen: [] }));
    expect(strip()).toBeNull();
    expect(soundItem()).toBeUndefined();
    expect(JSON.parse(window.localStorage.getItem('nocturne.screen') ?? '{}')).toEqual(getThisScreen());
  });

  it('a mute that runs out is shown as over, though nothing happens that says so', async () => {
    const { setThisScreen, useCommands } = await openPage();
    await click(document.body);
    act(() => setThisScreen({ muted_until: Date.now() + 15 * 60_000 }));
    const unmute = () => Object.values(useCommands.getState().commands).some((command) => command.title === 'Unmute this screen');
    expect([soundItem()?.textContent?.startsWith('Muted until '), unmute()]).toEqual([true, true]);
    await pass(16 * 60_000);
    expect([soundItem()?.textContent, unmute()]).toEqual(['Sound on', false]);
  });

  it('a channel changed or switched off in Monitoring counts at once', async () => {
    await openPage();
    await click(document.body);
    await announce(firing());
    expect(strip()?.textContent).toContain('Ringing');
    const change = async (channel: ReturnType<typeof screenChannel>) => {
      engine.answers['notify.channels.list'] = [channel];
      await emit('monitor.status_changed', { what: 'channel', channel_id: channel.id });
      await pass(100);
    };
    const quiet = quietAroundT0('none');
    await change(screenChannel('builtin.screens', {}, { quiet }));
    expect(strip()?.textContent).toContain('Quiet hours');
    expect(soundItem()?.textContent).toBe(`Quiet hours until ${quiet.to}`);
    await change(screenChannel('builtin.screens', { enabled: false }));
    expect(strip()).toBeNull();
    expect(document.querySelector('footer button')).toBeNull();
  });

  it('a channel list that cannot be read is asked for again until it can', async () => {
    engine.answers['notify.channels.list'] = new Error('the engine is busy');
    engine.answers['alerts.list'] = [firing({ title: 'Core switch is not answering' })];
    await openPage();
    expect(strip()).toBeNull();
    engine.answers['notify.channels.list'] = [screenChannel('builtin.screens')];
    await pass(15_000);
    expect(strip()?.textContent).toContain('Core switch is not answering');
  });

  it('an engine that could not say what it can do when the page opened is asked again until it does', async () => {
    const methods = engine.answers['app.methods'];
    engine.answers['app.methods'] = new Error('the engine is starting');
    engine.answers['alerts.list'] = [firing({ title: 'Core switch is not answering' })];
    await openPage();
    expect(strip()).toBeNull();
    engine.answers['app.methods'] = methods;
    await pass(15_000);
    expect(strip()?.textContent).toContain('Core switch is not answering');
    // It has said so: it is not asked for ever.
    const asked = engine.calls.filter((method) => method === 'app.methods').length;
    await pass(60_000);
    expect(engine.calls.filter((method) => method === 'app.methods')).toHaveLength(asked);
  });

  it('after a break in the connection the alerts are read again', async () => {
    const { useConnection } = await openPage();
    const reads = () => engine.calls.filter((method) => method === 'alerts.list').length;
    expect(reads()).toBe(1);
    engine.answers['alerts.list'] = [firing({ title: 'Announced meanwhile' })];
    await act(async () => {
      useConnection.setState({ state: 'offline' });
      useConnection.setState({ state: 'online' });
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(reads()).toBe(2);
    expect(strip()?.textContent).toContain('Announced meanwhile');
  });

  it('a click on the notification of an alert brings the window forward and opens the alert', async () => {
    const shown: { title: string; tag?: string; onclick: (() => void) | null }[] = [];
    vi.stubGlobal('isSecureContext', true);
    vi.stubGlobal(
      'Notification',
      class {
        static permission = 'granted';
        onclick = null;
        tag?: string;
        constructor(readonly title: string, { tag }: NotificationOptions) {
          this.tag = tag;
          shown.push(this);
        }
        close() {}
      },
    );
    const { setThisScreen } = await openPage();
    act(() => setThisScreen({ browser_notifications: true }));
    await click(document.body);
    // In front, looked at: the strip is enough.
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    await announce(firing());
    expect(shown).toEqual([]);
    act(() => visibility('hidden'));
    const alert = firing();
    await announce(alert);
    expect(shown).toMatchObject([{ title: 'Critical alert', tag: alert.id }]);
    const forward = vi.spyOn(window, 'focus').mockImplementation(() => {});
    await act(async () => shown[0]?.onclick?.());
    expect(forward).toHaveBeenCalledTimes(1);
    expect(address).toBe(`/monitoring/alerts?alert=${alert.id}`);
  });

  it('the desktop asks for no click, listens to every channel and leaves the title and Notification alone', async () => {
    const touched = vi.fn();
    vi.stubGlobal('isSecureContext', true);
    vi.stubGlobal('Notification', new Proxy(function () {}, { get: touched, construct: touched }));
    window.localStorage.setItem(
      'nocturne.screen',
      JSON.stringify({
        v: 1, listen: [], sound: true, speech: true, browser_notifications: true, title_mark: true, start_without_click: false,
        volume: 70, voice: null, own_sound: null, muted_until: null,
      }),
    );
    engine.answers['notify.channels.list'] = [screenChannel('builtin.screens', {}, { system_notification: 'always' })];
    await openPage('tauri');
    expect(audio.made).toHaveLength(1);
    expect(soundItem()?.textContent).toBe('Sound on');
    act(() => visibility('hidden'));
    await announce(firing());
    await pass(2_000);
    expect(audio.frequencies().slice(0, 2)).toEqual([960, 770]);
    expect(document.title).toBe('Devices · Nocturne');
    expect(touched).not.toHaveBeenCalled();
  });

  it('the palette mutes, unmutes and asks before it acknowledges', async () => {
    const { useCommands, getThisScreen } = await openPage();
    const titles = () => Object.values(useCommands.getState().commands).map((command) => command.title);
    const run = (title: string) =>
      act(async () => {
        await Object.values(useCommands.getState().commands).find((command) => command.title === title)?.run();
      });
    expect(titles()).toEqual([
      'Mute this screen for 15 minutes',
      'Mute this screen for an hour',
      'Mute this screen for four hours',
      'Mute this screen until I unmute it',
    ]);
    for (const [title, minutes] of [
      ['Mute this screen for 15 minutes', 15],
      ['Mute this screen for an hour', 60],
      ['Mute this screen for four hours', 240],
    ] as const) {
      await run(title);
      expect(getThisScreen().muted_until).toBe(Date.now() + minutes * 60_000);
    }
    await run('Mute this screen until I unmute it');
    expect(getThisScreen().muted_until).toBe('manual');
    await run('Unmute this screen');
    expect(getThisScreen().muted_until).toBeNull();
    expect(titles()).not.toContain('Unmute this screen');

    await announce(firing({ title: 'Core switch is not answering' }));
    await run('Acknowledge the alert on the strip…');
    expect(document.querySelector('[aria-modal="true"]')?.textContent).toContain('Core switch is not answering');
    expect(engine.calls).not.toContain('alerts.ack');
  });
});
