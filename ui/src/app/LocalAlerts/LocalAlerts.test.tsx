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
import type { ConnectionState } from '@/api/client';
import type { AppEvent } from '@/api/events';
import type { Alert, Severity } from '@/api/types/monitor';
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

// The first test here loads the whole page, and so does every one after it.
// Alone that is under a second; beside the other files on a busy machine it
// went past the default five. What is left of a test that ran out of time
// goes on into the next one's clock and its half-drawn page, and then every
// test after it fails as well.
vi.setConfig({ testTimeout: 60_000 });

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
async function openPage(transport: 'http' | 'tauri' = 'http', state: ConnectionState = 'online') {
  vi.resetModules();
  const { useConnection } = await import('@/api/connection');
  useConnection.setState({ transport, state });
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
const button = (name: string) => [...(strip()?.querySelectorAll('button') ?? [])].find((found) => found.textContent === name);
const soundItem = () => [...document.querySelectorAll('footer button')].find((item) => /sound|muted|quiet|no alerts/i.test(item.textContent ?? ''));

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
    const unknown = Object.assign(new Error('unknown method: app.methods'), { code: 'unknown_method' });
    for (const methods of [undefined, ['app.methods', 'devices.list'], unknown]) {
      engine.calls = [];
      engine.answers['app.methods'] = methods;
      await openPage();
      await announce(firing());
      await pass(60_000);
      expect(engine.calls).toEqual(['app.methods']);
      expect(strip()).toBeNull();
      expect(soundItem()).toBeUndefined();
      expect(document.querySelector('[aria-live]')).toBeNull();
      expect(audio.made).toHaveLength(0);
      act(() => root?.unmount());
      root = null;
    }
  });

  /** Keeps presses to itself, as menus and editors on a page do. */
  const keeps = (element: Element, ...types: string[]) => {
    for (const type of types) element.addEventListener(type, (event) => event.stopPropagation());
  };

  it('monitoring switched off for everybody is said on the strip and beside the sound, and stops the repeats until it is on again', async () => {
    const sounds = () => audio.frequencies().length;
    engine.answers['app.methods'] = [...METHODS, 'alerts.summary'];
    engine.answers['alerts.summary'] = { monitoring_off: null };
    await openPage('tauri');
    const down = firing({ title: 'Core switch is not answering' });
    await announce(down);
    await pass(3_000);
    const once = sounds();
    expect(once).toBeGreaterThan(0);

    engine.answers['alerts.summary'] = { monitoring_off: { last_look_at: T0 } };
    await emit('settings.changed', { section: 'monitoring' });
    await pass(1_000);
    const sentence = 'Monitoring is switched off: nothing here has been looked at since';
    expect(strip()?.textContent).toContain(sentence);
    expect(soundItem()?.textContent).toBe('Sound on, monitoring off');
    await pass(3 * 60_000);
    expect(sounds()).toBe(once);

    engine.answers['alerts.summary'] = { monitoring_off: null, monitoring_on_again_at: Date.now() };
    await emit('settings.changed', { section: 'monitoring' });
    await pass(61_000);
    expect(strip()?.textContent).not.toContain(sentence);
    expect(soundItem()?.textContent).toBe('Sound on');
    expect(sounds(), 'whether it still holds is not known yet').toBe(once);
    await announce({ ...down, notified_at: Date.now() });
    await pass(3_000);
    expect(sounds()).toBe(2 * once);
    expect(strip()?.textContent).toContain('Rang here 1 of 10 times');
  });

  it('a click anywhere on the page turns sound on, also on something that keeps clicks to itself', async () => {
    await openPage();
    const editor = document.createElement('div');
    document.body.append(editor);
    keeps(editor, 'pointerdown', 'pointerup', 'keydown', 'click');
    await click(editor);
    expect(soundItem()?.textContent).toBe('Sound on');
  });

  it('the click that turns sound on does not open the settings as well; the next one does', async () => {
    await openPage();
    keeps(soundItem()!, 'pointerdown');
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
      keeps(soundItem()!, 'keydown');
      expect(soundItem()?.textContent).toBe('Sound waits for a click');
      act(() => {
        activation.use();
        if (key) soundItem()!.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));
      });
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
    expect(audio.made).toHaveLength(0);
    activation.use();
    await act(async () => void button('Turn on sound here')!.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true })));
    await pass(0);
    expect(audio.frequencies().slice(0, 2)).toEqual([960, 770]);
    expect(button('Turn on sound here')).toBeUndefined();
    expect(strip()?.textContent).toContain('Rang here 1 of 10 times');
    await pass(1_000);
    await click(button('Silence here')!);
    expect(strip()?.textContent).toContain('Silenced here');
  });

  it('the first click on a page counts where it lands as well: it turns sound on and does what its button says', async () => {
    await openPage();
    const alert = firing({ title: 'Core switch is not answering' });
    await announce(alert);
    await pass(3_000);
    expect(button('Turn on sound here')).toBeDefined();
    await click(button('Acknowledge…')!);
    expect(soundItem()?.textContent).toBe('Sound on');
    expect(button('Turn on sound here')).toBeUndefined();
    expect(document.querySelector('[aria-modal="true"]')?.textContent).toContain('Core switch is not answering');
  });

  it('what sounded here before the page was loaded again does not sound twice', async () => {
    await openPage();
    await click(document.body);
    const alert = firing();
    await announce(alert);
    await pass(3_000);
    const rings = audio.frequencies().length;
    expect(rings).toBeGreaterThan(0);
    act(() => root?.unmount());
    engine.answers['alerts.list'] = [alert];
    await openPage();
    await click(document.body);
    await pass(5_000);
    expect(audio.frequencies()).toHaveLength(rings);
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
    // Settings tells it to whoever opens them later too, after the click that turned sound on.
    const { useSoundRefusedAtLoad } = await import('.');
    let refused: boolean | undefined;
    const Later = () => ((refused = useSoundRefusedAtLoad()), null);
    await click(document.body);
    act(() => audio.made[0]?.run());
    expect(soundItem()?.textContent).toBe('Sound on');
    act(() => root?.render(<Later />));
    expect(refused).toBe(true);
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

    // The page goes to the background: the tab carries a count and no name, by turns with its own title.
    const titles: string[] = [document.title];
    act(() => visibility('hidden'));
    for (let turn = 0; turn < 3; turn += 1, await pass(1_000)) titles.push(document.title);
    act(() => visibility('visible'));
    titles.push(document.title);
    const [own, marked] = ['Devices · Nocturne', '(!) 1 alert — Nocturne'];
    expect(titles).toEqual([own, marked, own, marked, own]);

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

  it('for somebody who asked for less motion the tab’s title does not take turns', async () => {
    vi.stubGlobal('matchMedia', (query: string) => ({ matches: /reduce/.test(query), addEventListener() {}, removeEventListener() {} }));
    await openPage();
    await announce(firing());
    act(() => visibility('hidden'));
    for (let turn = 0; turn < 3; turn += 1, await pass(1_000)) expect(document.title).toBe('(!) 1 alert — Devices · Nocturne');
  });

  it('the bell has every alert that rang here in the tone of its severity, with its device when it has one', async () => {
    const { useToasts } = await openPage();
    for (const severity of ['critical', 'high', 'medium', 'low', 'info', 'dire'] as Severity[]) {
      await announce(firing({ severity, title: `${severity} one`, device: severity === 'high' ? 'CORE-SW1' : null, lab: false }));
    }
    expect(useToasts.getState().history.map(({ tone, title, description }) => [tone, title, description]).reverse()).toEqual([
      ['error', 'Critical alert: critical one', 'Device down'],
      ['error', 'High alert: high one', 'CORE-SW1 · Device down'],
      ['warning', 'Medium alert: medium one', 'Device down'],
      ['info', 'Low alert: low one', 'Device down'],
      ['info', 'Info alert: info one', 'Device down'],
      // Of an engine newer than this page.
      ['info', 'Unknown alert: dire one', 'Device down'],
    ]);
  });

  it('an alert on a channel made a moment ago has the list of channels read again, and nothing else', async () => {
    await openPage();
    engine.calls = [];
    engine.answers['notify.channels.list'] = [screenChannel('builtin.screens'), screenChannel('night')];
    await announce(firing({ screens: ['night'], title: 'Core switch is not answering' }));
    await pass(100);
    expect(engine.calls).toEqual(['notify.channels.list']);
    expect(strip()?.textContent).toContain('Core switch is not answering');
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
    expect(soundItem()?.getAttribute('title')).toBe('In their quiet hours: Nocturne screens. Alerts are still shown.');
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

  it('the alerts and the channels are read again after a break in the connection, and when it opens after the page had read them', async () => {
    const { useConnection } = await openPage('http', 'connecting');
    const reads = (list = 'alerts.list') => engine.calls.filter((method) => method === list).length;
    const goes = async (...states: ConnectionState[]) => {
      for (const state of states) act(() => useConnection.setState({ state }));
      await pass(0);
    };
    expect([reads(), reads('notify.channels.list')]).toEqual([1, 1]);
    // Raised, and the channel edited, before there was a stream of events to tell of either.
    engine.answers['alerts.list'] = [firing({ title: 'Announced in between' })];
    engine.answers['notify.channels.list'] = [screenChannel('builtin.screens', { name: 'Night shift' }, { quiet: quietAroundT0('none') })];
    await goes('online');
    expect([reads(), reads('notify.channels.list')]).toEqual([2, 2]);
    expect(strip()?.textContent).toMatch(/Announced in between.*Quiet hours/);

    engine.answers['alerts.list'] = [firing({ title: 'Announced meanwhile' })];
    await goes('offline', 'connecting', 'online');
    expect(reads()).toBe(3);
    expect(strip()?.textContent).toContain('Announced meanwhile');
    await goes('online');
    expect(reads()).toBe(3);
  });

  it('a screen that is not connected says that no alert can arrive, on the status bar at once and to a screen reader once it lasts', async () => {
    const { useConnection } = await openPage('http', 'connecting');
    const goes = (state: ConnectionState) => act(() => useConnection.setState({ state }));
    const item = () => [...document.querySelectorAll('footer button')].map((found) => found.textContent);
    const polite = () => document.querySelector('[aria-live="polite"]')?.textContent;
    expect(item()).toEqual(['No alerts: not connected']);
    // It asks for no click now, so a click is for the settings, as on any other day.
    await click(soundItem()!);
    expect(address).toBe('/settings/screen');
    expect(item()).toEqual(['No alerts: not connected']);
    // It never stood: a page that is only opening has nothing to say of losing it.
    await pass(31_000);
    expect(polite()).toBe('');
    goes('online');
    expect(item()).toEqual(['Sound on']);
    await pass(60_000);

    // A laptop closed and opened again.
    goes('offline');
    expect(item()).toEqual(['No alerts: not connected']);
    await pass(25_000);
    goes('online');
    await pass(60_000);
    expect([item(), polite()]).toEqual([['Sound on'], '']);

    goes('offline');
    await pass(31_000);
    expect(polite()).toBe('No alerts: not connected');
    await pass(60_000);
    expect(polite()).toBe('');
    goes('online');
    expect(polite()).toBe('Connected again: alerts arrive');
    expect(audio.frequencies()).toEqual([]);
    // And so it is the next time.
    goes('offline');
    await pass(31_000);
    expect(polite()).toBe('No alerts: not connected');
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

    // A test is about no alert.
    await emit('notify.screen_tested', { channel_id: 'builtin.screens', name: 'Nocturne screens' });
    expect(shown).toHaveLength(2);
    await act(async () => shown[1]?.onclick?.());
    expect(address).toBe('/monitoring/alerts');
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

  it('the desktop where nothing can play says so of its window, and not of a browser', async () => {
    vi.stubGlobal('AudioContext', undefined);
    await openPage('tauri');
    await announce(firing());
    await pass(3_000);
    expect(soundItem()?.textContent).toBe('No sound in this window');
    expect(strip()?.textContent).toContain('No sound in this window');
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
