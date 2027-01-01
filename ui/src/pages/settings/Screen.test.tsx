// @vitest-environment happy-dom
/**
 * Settings → This screen, as a person meets it: the real section, with the
 * choices, the gate, the player and the speaker of `LocalAlerts` running
 * beside it as the shell runs them. The engine answers from a table and keeps
 * a list of what it was asked; the browser's audio, speech, notifications and
 * files are stand-ins.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter, Route, Routes } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AppEvent } from '@/api/events';
import type { ChannelRow } from '@/api/types/monitor';
import { fakeActivation, fakeAudio, fakeBroadcast, fakeIndexedDb, fakeSpeech, fullStorage } from '@/app/LocalAlerts/fakes.fixture';
import { firing, screenChannel } from '@/app/LocalAlerts/harness.fixture';
import type { ThisScreenPrefs } from '@/app/LocalAlerts';

// A page that loads reads every one of its modules anew, and these tests load
// many. On a machine busy with eight times what it can do the first of them
// went past the default five seconds, and took the ones after it with it.
vi.setConfig({ testTimeout: 60_000 });

const engine = vi.hoisted(() => ({
  /** Every method the page has called. */
  calls: [] as string[],
  /** What each method answers; an `Error` is refused with, and a method not named never answers. */
  answers: {} as Record<string, unknown>,
  handlers: new Set<{ topic: string; handler: (event: AppEvent) => void }>(),
}));

vi.mock('@/api/client', async (original) => ({
  ...(await original<object>()),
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

const METHODS = ['app.methods', 'notify.channels.list', 'alerts.list', 'alerts.ack', 'settings.get', 'settings.set'];
/** What the page may ask with nobody's consent: none of these changes anything. */
const READS = ['alerts.list', 'app.methods', 'notify.channels.list'];

/** A Saturday, at three in the morning by this computer's clock. */
const NOW = new Date(2026, 11, 5, 3, 0, 0).getTime();

let root: Root | null = null;
let audio: ReturnType<typeof fakeAudio>;
let activation: ReturnType<typeof fakeActivation>;

const DEFAULTS: ThisScreenPrefs = {
  v: 1,
  listen: 'all',
  sound: true,
  speech: true,
  browser_notifications: false,
  title_mark: true,
  start_without_click: false,
  volume: 70,
  voice: null,
  own_sound: null,
  muted_until: null,
};
const GONG = { name: 'gong.ogg', bytes: 48_000, duration_ms: 2_400, severities: ['critical', 'high'] } as const;

// ------------------------------------------------------------------ the page

interface Open {
  desktop?: boolean;
  /** What this browser kept from before. */
  prefs?: Partial<ThisScreenPrefs>;
  /** Opens the whole of Settings at this address instead of the section alone. */
  at?: string;
}

/** The page as it loads: every module's own state is new, and what the browser kept is read. */
async function open({ desktop = false, prefs, at }: Open = {}): Promise<void> {
  close();
  vi.resetModules();
  if (prefs) keep(prefs);
  const { useConnection } = await import('@/api/connection');
  useConnection.setState({ transport: desktop ? 'tauri' : 'http', state: 'online' });
  const { createQueryClient } = await import('@/api/queryClient');
  const { LocalAlerts } = await import('@/app/LocalAlerts');
  const { ConfirmHost } = await import('@/design/Dialog');
  const { Screen } = await import('./Screen');
  const Settings = at ? (await import('./index')).default : Screen;
  const host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  act(() =>
    root?.render(
      <QueryClientProvider client={createQueryClient()}>
        <MemoryRouter initialEntries={[at ?? '/']}>
          <LocalAlerts />
          <main>
            <Routes>
              <Route path={at ? '/settings/:section?' : '*'} element={<Settings />} />
            </Routes>
          </main>
          <ConfirmHost />
        </MemoryRouter>
      </QueryClientProvider>,
    ),
  );
  // `app.methods` answers, then what is asked because of it.
  await pass(10);
  await pass(10);
}

function close(): void {
  act(() => root?.unmount());
  root = null;
  for (const node of [...document.body.childNodes]) node.remove();
}

const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

async function emit(topic: string, payload: unknown): Promise<void> {
  await act(async () => {
    for (const { topic: wanted, handler } of [...engine.handlers]) if (wanted === topic) handler({ topic, payload, at: Date.now() });
    await vi.advanceTimersByTimeAsync(0);
  });
  await pass(100);
}

/** What this browser keeps, once something was chosen. */
const kept = () => JSON.parse(window.localStorage.getItem('nocturne.screen') ?? 'null') as ThisScreenPrefs | null;
const keep = (prefs: Partial<ThisScreenPrefs>) => window.localStorage.setItem('nocturne.screen', JSON.stringify({ ...DEFAULTS, ...prefs }));

/** The choices are changed in another tab of this browser. */
async function changeElsewhere(prefs: Partial<ThisScreenPrefs>): Promise<void> {
  keep(prefs);
  await act(async () => void window.dispatchEvent(Object.assign(new Event('storage'), { key: 'nocturne.screen' })));
}

/** The screen channels the engine has; `changeChannels` changes them while the page is open. */
const channels = (...rows: ChannelRow[]) => void (engine.answers['notify.channels.list'] = rows);
async function changeChannels(...rows: ChannelRow[]): Promise<void> {
  channels(...rows);
  await emit('monitor.status_changed', { what: 'channel', channel_id: rows[0]?.id ?? 'gone' });
}

// ------------------------------------------------------------- what it shows

const main = () => document.querySelector('main') as HTMLElement;
const words = (node: Element | null | undefined) => (node?.textContent ?? '').replace(/\s+/g, ' ').trim();
/** A control by the start of its name, as a screen reader says it. */
const control = <E extends HTMLElement>(selector: string, name: string) =>
  [...main().querySelectorAll<E>(selector)].find((el) => (el.getAttribute('aria-label') ?? words(el.closest('label') ?? el)).startsWith(name));
const button = (name: string) => control<HTMLButtonElement>('button', name);
const toggle = (name: string) => control<HTMLInputElement>('input[role="switch"]', name);
const radio = (name: string) => control<HTMLInputElement>('input[type="radio"]', name);
const box = (name: string) => control<HTMLInputElement>('input[type="checkbox"]:not([role])', name);
const select = (name: string) => control<HTMLSelectElement>('select', name);
const options = (name: string) => [...(select(name)?.options ?? [])].map((option) => words(option));

/** The text beside a control, under its name: what it does, or what is wrong with it. */
function help(label: string): string {
  const name = [...main().querySelectorAll('section span')].find((node) => node.children.length === 0 && words(node) === label);
  return words(name?.parentElement?.querySelector('p'));
}
/** What the last press beside a control came to. */
const result = (label: string) => {
  const name = [...main().querySelectorAll('section span')].find((node) => node.children.length === 0 && words(node) === label);
  return words(name?.parentElement?.nextElementSibling?.querySelector('p[aria-live]'));
};

const card = () => main().querySelector<HTMLElement>('[role="group"][aria-label="Sound on this screen now"]');
/** The card at the top: its word, and its sentence. */
const cardSays = () => [words(card()?.querySelector('[role="status"] > span')), words(card()?.querySelector('[role="status"] p'))];

// ------------------------------------------------------------ what one does

/** A mouse click, with every event a browser sends for one. `during` runs while the button is down. */
async function click(target: Element | undefined | null, during?: () => void): Promise<void> {
  if (!target) throw new Error('there is nothing to press');
  await act(async () => {
    activation.use();
    target.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
    await vi.advanceTimersByTimeAsync(80);
  });
  during?.();
  await act(async () => {
    target.dispatchEvent(new PointerEvent('pointerup', { bubbles: true }));
    target.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, detail: 1 }));
    await vi.advanceTimersByTimeAsync(20);
  });
}

/** Sets a slider, a list or a search field, past React's own record of its value. */
async function set(target: HTMLInputElement | HTMLSelectElement | undefined, value: string): Promise<void> {
  if (!target) throw new Error('there is nothing to set');
  const type = target instanceof HTMLSelectElement ? HTMLSelectElement : HTMLInputElement;
  await act(async () => {
    Object.getOwnPropertyDescriptor(type.prototype, 'value')?.set?.call(target, value);
    target.dispatchEvent(new Event(type === HTMLSelectElement ? 'change' : 'input', { bubbles: true }));
    await vi.advanceTimersByTimeAsync(20);
  });
}

/** Picks from the menu a button opened. */
const pick = (label: string) => click([...document.querySelectorAll('[role="menuitem"]')].find((item) => words(item) === label));
const answer = (label: string) => click([...document.querySelectorAll('[aria-modal="true"] button')].find((item) => words(item) === label));

/** A sound file whose text is the length it decodes to, in seconds. */
const soundFile = (name: string, seconds: string | Uint8Array<ArrayBuffer>) => new File([seconds], name);

async function choose(file: File): Promise<void> {
  const input = main().querySelector<HTMLInputElement>('input[type="file"]');
  if (!input) throw new Error('no file can be chosen');
  const emptied = vi.fn();
  Object.defineProperty(input, 'files', { value: [file], configurable: true });
  Object.defineProperty(input, 'value', { set: emptied, get: () => `C:\\fakepath\\${file.name}`, configurable: true });
  await act(async () => {
    input.dispatchEvent(new Event('change', { bubbles: true }));
    await vi.advanceTimersByTimeAsync(50);
  });
  // Or a browser would call the same file, chosen again once it was put right, no change.
  expect(emptied).toHaveBeenCalledWith('');
}

// --------------------------------------------------------- what a browser has

const voice = (name: string, lang: string, localService = true) => ({ voiceURI: `voice:${name}`, name, lang, localService });
type Voice = ReturnType<typeof voice>;

function speaks(voices: Voice[], options?: { endless: boolean }) {
  const speech = fakeSpeech(voices, options);
  const synthesis = Object.assign(new EventTarget(), speech.apis.synthesis);
  vi.stubGlobal('speechSynthesis', synthesis);
  vi.stubGlobal('SpeechSynthesisUtterance', speech.apis.Utterance);
  return { ...speech, synthesis };
}

function notifies(permission: NotificationPermission) {
  const shown: { title: string; body?: string }[] = [];
  const made: FakeNotification[] = [];
  const asked = vi.fn<() => Promise<NotificationPermission>>();
  class FakeNotification {
    static permission = permission;
    static async requestPermission() {
      FakeNotification.permission = await asked();
      return FakeNotification.permission;
    }
    onclick: (() => void) | null = null;
    close = vi.fn();
    constructor(title: string, { body }: NotificationOptions = {}) {
      shown.push({ title, body });
      made.push(this);
    }
  }
  vi.stubGlobal('Notification', FakeNotification);
  return { asked, shown, made };
}

/** A browser that keeps files for the page, unless it `refuses`, and a decoder that reads a file's length from its text. Answers how many it keeps. */
function keepsFiles(refuses?: Parameters<typeof fakeIndexedDb>[0]): () => number {
  const { indexedDB, stores } = fakeIndexedDb(refuses);
  vi.stubGlobal('indexedDB', indexedDB);
  vi.stubGlobal(
    'OfflineAudioContext',
    class {
      async decodeAudioData(bytes: ArrayBuffer) {
        const duration = Number(new TextDecoder().decode(bytes));
        if (Number.isNaN(duration)) throw new DOMException('Unable to decode audio data', 'EncodingError');
        return { duration };
      }
    },
  );
  return () => stores.get('sound')?.size ?? 0;
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.useFakeTimers();
  vi.setSystemTime(NOW);
  window.localStorage.clear();
  audio = fakeAudio({ allowed: true });
  activation = fakeActivation();
  vi.stubGlobal('AudioContext', audio.Context);
  vi.stubGlobal('BroadcastChannel', fakeBroadcast());
  vi.stubGlobal('isSecureContext', true);
  Object.defineProperty(navigator, 'userActivation', { value: activation, configurable: true });
  speaks([voice('Daniel', 'en-GB')]);
  notifies('default');
  keepsFiles();
  engine.calls = [];
  engine.handlers.clear();
  engine.answers = { 'app.methods': METHODS, 'alerts.list': [] };
  channels(screenChannel('builtin.screens'));
});

afterEach(() => {
  close();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

describe('Settings → This screen', () => {
  // ---------------------------------------------- the tests the plan names

  it('in the desktop this screen offers no channel choice, no browser notifications and no tab mark', async () => {
    const touched = vi.fn();
    vi.stubGlobal('Notification', new Proxy(function () {}, { get: touched, construct: touched }));
    channels(screenChannel('builtin.screens'), screenChannel('night', { name: 'Night shift' }));
    const offered = () => ({
      groups: [...main().querySelectorAll('h3')].map(words),
      switches: [...main().querySelectorAll('[role="switch"]')].map((el) => el.getAttribute('aria-label')),
      channels: main().querySelectorAll('[role="radiogroup"], [aria-label="Screen channels"]').length,
    });

    await open({ desktop: true, prefs: { listen: [] } });
    expect(offered()).toEqual({
      groups: ['Sound', 'Speech', 'A sound of your own'],
      switches: ['Sound on this screen', 'Say alerts aloud'],
      channels: 0,
    });
    expect(cardSays()[1]).toBe('An alert on Night shift or Nocturne screens makes its sound here.');
    expect(help('Sound file')).toContain('This installation keeps a copy, which never leaves it.');
    expect(control('input', 'Volume')).toBeDefined();
    expect(select('Voice')).toBeDefined();
    expect(button('Mute here')).toBeDefined();
    expect(button('Choose a sound…')).toBeDefined();
    const listens = 'The desktop application listens to every screen channel; the channels are set up in Monitoring → Rules.';
    expect(words(main())).toContain(listens);
    // Nor does it look: the desktop's `Notification` is a stand-in the page may not touch.
    expect(touched).not.toHaveBeenCalled();

    vi.stubGlobal('Notification', undefined);
    await open();
    expect(offered()).toEqual({
      groups: ['What this screen listens to', 'Sound', 'Speech', 'When this page is out of sight', 'A sound of your own'],
      switches: ['Sound on this screen', 'Play sound without waiting for a click', 'Say alerts aloud', 'Mark the tab'],
      channels: 2,
    });
    expect(words(main())).not.toContain(listens);
  });

  it('browser notifications are asked for only from their button and never over plain http', async () => {
    const { asked } = notifies('default');
    await open();
    expect(result('Browser notifications')).toBe('');
    await click(toggle('Mark the tab'));
    await click(button('Turn on sound here') ?? button('Play a sample here'));
    await pass(60_000);
    expect(asked).not.toHaveBeenCalled();
    expect(toggle('Browser notifications')).toBeUndefined();

    let answerTheBrowser: (permission: NotificationPermission) => void = () => {};
    asked.mockImplementation(() => new Promise((resolve) => (answerTheBrowser = resolve)));
    await click(button('Allow browser notifications…'));
    expect(asked).toHaveBeenCalledTimes(1);
    expect(result('Browser notifications')).toBe('Answer the browser’s question, beside the address.');
    // Pressed again while the question is open, it asks nothing more.
    await click(button('Allow browser notifications…'));
    expect(asked).toHaveBeenCalledTimes(1);
    await act(async () => answerTheBrowser('default'));
    expect(result('Browser notifications')).toBe('The browser’s question was closed without an answer.');
    expect(kept()?.browser_notifications).toBe(false);

    button('Allow browser notifications…')?.focus();
    await click(button('Allow browser notifications…'));
    expect(result('Browser notifications')).toBe('Answer the browser’s question, beside the address.');
    await act(async () => answerTheBrowser('granted'));
    expect(button('Allow browser notifications…')).toBeUndefined();
    expect(result('Browser notifications')).toBe('');
    // Where the button was, and not the top of the page, is where a keyboard goes on.
    expect(document.activeElement?.contains(toggle('Browser notifications') ?? null)).toBe(true);
    expect(document.activeElement?.getAttribute('aria-label')).toBe('Browser notifications');
    expect(toggle('Browser notifications')?.checked).toBe(true);
    expect(kept()?.browser_notifications).toBe(true);
    expect(asked).toHaveBeenCalledTimes(2);

    // Over plain HTTP no browser shows one, whatever its `Notification` says.
    for (const permission of ['default', 'granted'] as const) {
      const plain = notifies(permission);
      vi.stubGlobal('isSecureContext', false);
      await open();
      expect(button('Allow browser notifications…')).toBeUndefined();
      expect(toggle('Browser notifications')).toBeUndefined();
      expect(help('Browser notifications')).toContain('this one came over plain HTTP');
      expect(help('Browser notifications')).toContain('--tls-cert and --tls-key');
      expect(plain.asked).not.toHaveBeenCalled();
    }
  });

  it('the section says its choices stay on this computer and calls no method that writes', async () => {
    const fetched = vi.fn();
    vi.stubGlobal('fetch', fetched);
    channels(screenChannel('builtin.screens'), screenChannel('night', { name: 'Night shift' }, { speak: true }));

    for (const desktop of [false, true]) {
      notifies('granted');
      window.localStorage.clear();
      await open({ desktop });
      expect(words(main())).toContain(
        `These choices are kept by this ${desktop ? 'installation' : 'browser'} on this computer and change nothing for anybody else.`,
      );
      await choose(soundFile('gong.ogg', '2'));

      // Every control there is, once, with those that come because of another; the removal, which takes some away, last.
      const pressed: string[] = [];
      for (;;) {
        const left = [...main().querySelectorAll<HTMLInputElement>('button, select, input:not([type="file"])')]
          .map((el) => ({ el, name: el.getAttribute('aria-label') ?? words(el.closest('label') ?? el) }))
          .filter(({ name }) => !pressed.includes(name));
        const next = left.find(({ name }) => name !== 'Remove…') ?? left[0];
        if (!next) break;
        pressed.push(next.name);
        if (next.el instanceof HTMLSelectElement) await set(next.el, [...next.el.options].at(-1)?.value ?? '');
        else if (next.el.type === 'range') await set(next.el, '35');
        else await click(next.el);
        if (next.name === 'Mute here') await pick('Until unmuted');
        if (next.name === 'Remove…') await answer('Remove');
        await pass(2_000);
      }
      const both = ['Mute here', 'Unmute', 'Play a sample here', 'Voice', 'Hear it here', 'Play it here', 'Info', 'Remove…'];
      expect(pressed).toEqual(expect.arrayContaining(desktop ? both : [...both, 'Mark the tab', 'Show one here']));
      expect(kept()).toMatchObject({ sound: false, volume: 35, speech: false, own_sound: null });
    }
    expect([...new Set(engine.calls)].sort()).toEqual(READS);
    expect(fetched).not.toHaveBeenCalled();
  });

  // ----------------------------------------------------------- in Settings

  it('is offered by a build that has notification channels, after General, and by no other', async () => {
    await open({ at: '/settings/screen' });
    const sections = () => [...main().querySelectorAll('nav a')].map(words);
    expect(sections()).toEqual(['General', 'This screen']);
    expect(card()).not.toBeNull();

    engine.answers['app.methods'] = METHODS.filter((method) => method !== 'notify.channels.list');
    await open({ at: '/settings/screen' });
    expect(sections()).toEqual(['General']);
    expect(card()).toBeNull();
    expect(words(main())).toContain('That settings section is not in this build');
  });

  it('every choice says what it does, and a choice made is confirmed where it was made', async () => {
    notifies('granted');
    await open({ prefs: { own_sound: { ...GONG, severities: ['critical'] } } });
    const labels = [
      'Sound on this screen',
      'Volume',
      'Play sound without waiting for a click',
      'Say alerts aloud',
      'Voice',
      'Mark the tab',
      'Browser notifications',
      'Sound file',
      'Plays for',
    ];
    for (const label of labels) expect(help(label), label).not.toBe('');

    /** The names of what "Saved" stands beside: a row, or the group it heads. */
    const saved = () =>
      [...main().querySelectorAll('[aria-live="polite"][data-show]')]
        .filter((el) => words(el) === 'Saved')
        .map((el) => words(el.parentElement?.previousElementSibling?.querySelector('h3, span')));
    expect(saved()).toEqual([]);
    const choices: [string, () => Promise<void>][] = [
      ['What this screen listens to', () => click(radio('Only those ticked here'))],
      ['Volume', () => set(control<HTMLInputElement>('input', 'Volume'), '35')],
      ['Voice', () => set(select('Voice'), 'voice:Daniel')],
      ['Plays for', () => click(box('Info'))],
      ...['Sound on this screen', 'Play sound without waiting for a click', 'Say alerts aloud', 'Mark the tab', 'Browser notifications'].map(
        (label): [string, () => Promise<void>] => [label, () => click(toggle(label))],
      ),
    ];
    for (const [label, make] of choices) {
      await make();
      expect(saved()).toEqual([label]);
    }
    await pass(1_500);
    expect(saved()).toHaveLength(1);
    await pass(500);
    expect(saved()).toEqual([]);
  });

  it('a browser that keeps nothing for the page says so, and promises nothing else', async () => {
    vi.stubGlobal('localStorage', fullStorage());
    for (const [desktop, keeper] of [
      [true, 'installation keeps nothing for this page'],
      [false, 'browser keeps nothing for this page (a private window may not)'],
    ] as const) {
      await open({ desktop });
      expect(words(main())).toContain(`This ${keeper}, so these choices last only until it is closed.`);
      expect(words(main())).not.toContain('are kept by this');
    }
    await click(toggle('Mark the tab'));
    expect(toggle('Mark the tab')?.checked).toBe(false);
    expect(words(main())).not.toContain('Saved');
  });

  it('finding out whether the browser keeps anything leaves nothing in it', async () => {
    await open();
    expect(Array.from({ length: window.localStorage.length }, (_, n) => window.localStorage.key(n))).toEqual([]);
  });

  // -------------------------------------------------------- the card on top

  it('the first press turns sound on, and does what was pressed before anything moves', async () => {
    await open();
    const waiting = [
      'Sound waits for a click',
      'This browser lets a page play sound only after you click or press a key on it. Alerts are shown either way.',
    ];
    expect(cardSays()).toEqual(waiting);
    expect(button('Turn on sound here')).toBeDefined();
    // Also a control that keeps its presses to itself.
    main().addEventListener('pointerdown', (event) => event.stopPropagation());
    await click(toggle('Mark the tab'), () => {
      // Sound is on by now; the card, above what is being pressed, waits for the click.
      expect(audio.made[0]?.state).toBe('running');
      expect(cardSays()).toEqual(waiting);
    });
    expect(cardSays()).toEqual(['Sound on', 'An alert on Nocturne screens makes its sound here.']);
    expect(button('Turn on sound here')).toBeUndefined();
    expect(kept()?.title_mark).toBe(false);
  });

  it('the mutes opened by the very first press hang from their button, also once the card above it has changed', async () => {
    await open();
    // While sound waits, the card is higher by the button that turns it on and a line more of text.
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const y = words(this) === 'Mute here' ? (button('Turn on sound here') ? 440 : 385) : 0;
      return { left: 90, top: y, width: 130, height: 28 } as DOMRect;
    });
    await click(button('Mute here'));
    expect(button('Turn on sound here')).toBeUndefined();
    const menu = document.querySelector<HTMLElement>('[role="menu"]');
    expect([menu?.getAttribute('aria-label'), menu?.style.top]).toEqual(['Mute this screen', '417px']);
  });

  it('a press whose click never comes does not hold the card for good', async () => {
    const press = async (ms: number, ended?: 'pointerup' | 'pointercancel') => {
      activation = fakeActivation();
      Object.defineProperty(navigator, 'userActivation', { value: activation, configurable: true });
      await open();
      await act(async () => {
        activation.use();
        main().dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
        if (ended) main().dispatchEvent(new PointerEvent(ended, { bubbles: true }));
        await vi.advanceTimersByTimeAsync(ms);
      });
    };
    // Let go elsewhere, or the start of a scroll.
    for (const ended of ['pointerup', 'pointercancel'] as const) {
      await press(350, ended);
      expect(cardSays()[0]).toBe('Sound waits for a click');
      await pass(100);
      expect(cardSays()[0], ended).toBe('Sound on');
    }
    // An end the page never hears of.
    await press(1_900);
    expect(cardSays()[0]).toBe('Sound waits for a click');
    await pass(200);
    expect(cardSays()[0]).toBe('Sound on');

    // From then on it waits for nothing: it follows a slider while that is dragged.
    const volume = control<HTMLInputElement>('input', 'Volume');
    act(() => void volume?.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })));
    await set(volume, '0');
    expect(cardSays()[0]).toBe('Sound off here');
  });

  it('turn on sound here says what to do where the browser still refuses', async () => {
    audio = fakeAudio({ allowed: false });
    vi.stubGlobal('AudioContext', audio.Context);
    for (const [desktop, waiting, advice] of [
      [false, 'This browser lets a page play sound only after', 'Allow sound for this site in the browser’s own settings, then try again.'],
      [true, 'This window can play sound only after', 'Check this computer’s sound output, then try again.'],
    ] as const) {
      await open({ desktop });
      await pass(1_100);
      expect(cardSays()[1]).toContain(waiting);
      await click(button('Turn on sound here'));
      expect(button('Turn on sound here')?.getAttribute('aria-busy')).toBe('true');
      await pass(1_100);
      expect(button('Turn on sound here')?.hasAttribute('aria-busy')).toBe(false);
      expect(cardSays()[1]).toContain(advice);
      expect(cardSays()[1]).toContain('Alerts are shown either way.');
      // Allowed after all. When it waits once more — the browser took the sound back — a click has not been tried yet.
      act(() => audio.made.at(-1)?.run());
      expect(cardSays()).toEqual(['Sound on', 'An alert on Nocturne screens makes its sound here.']);
      act(() => audio.made.at(-1)?.suspendByBrowser());
      expect(cardSays()[1]).toContain(waiting);
    }
  });

  it('says what sound does here now, and why', async () => {
    const off = 'Alerts are still shown.';
    const silent = 'so alerts make no sound and are not spoken here. They are still shown.';
    const strip = 'so no alert makes a sound or shows its strip here.';
    const quiet = { from: '22:00', to: '07:00', days: ['fri'], keep: 'critical' } as const;
    const builtin = screenChannel('builtin.screens');
    const night = screenChannel('night', { name: 'Night shift' }, { quiet: { ...quiet, days: ['fri'] } });
    const sounds = { critical: 'none', high: 'alarm', medium: 'none', low: 'none', info: 'none' } as const;
    const wall = screenChannel('wall', { name: 'Wall', min_severity: 'critical' }, { sounds });
    /** Quiet but for critical alerts, for which it has no sound either. */
    const mute = screenChannel('mute', { name: 'Mute' }, { quiet: { ...quiet, days: ['fri'] }, sounds });
    const cases: [Partial<ThisScreenPrefs>, ChannelRow[], string, string][] = [
      [{}, [builtin], 'Sound on', 'An alert on Nocturne screens makes its sound here.'],
      [{}, [builtin, night], 'Sound on', 'An alert on Night shift or Nocturne screens makes its sound here, outside its channel’s quiet hours.'],
      [{}, [builtin, { ...night, enabled: false }], 'Sound on', 'An alert on Nocturne screens makes its sound here.'],
      [{}, [1, 2, 3].map((n) => screenChannel(`c${n}`)), 'Sound on', 'An alert on c1, c2 or c3 makes its sound here.'],
      [{}, [1, 2, 3, 4].map((n) => screenChannel(`c${n}`)), 'Sound on', 'An alert on any of 4 channels makes its sound here.'],
      // Nothing is said of a channel that rings elsewhere, whether it would sound here or is quiet.
      [{ listen: ['wall'] }, [builtin, night, { ...wall, min_severity: 'high' }], 'Sound on', 'An alert on Wall makes its sound here.'],
      [{ listen: ['night'] }, [builtin, night], 'Quiet hours', `Quiet now: Night shift until 07:00 (critical alerts still sound). ${off}`],
      // A channel can be there to be seen only: it has no sound for any alert it is sent.
      [{}, [wall], 'Sound on', 'An alert on Wall is shown here without a sound: its channel has None for it.'],
      [{}, [wall, builtin], 'Sound on', 'An alert on Nocturne screens makes its sound here.'],
      [{}, [{ ...wall, min_severity: 'high' }], 'Sound on', 'An alert on Wall makes its sound here.'],
      [{ muted_until: NOW + 3_600_000 }, [builtin], 'Muted until 04:00', `No sound and no spoken line on this screen. ${off}`],
      [{ muted_until: 'manual' }, [builtin], 'Muted', `No sound and no spoken line on this screen. ${off}`],
      [{ sound: false }, [builtin], 'Sound off here', `Sound is switched off below, ${silent}`],
      [
        { volume: 0, muted_until: NOW + 3_600_000 },
        [builtin],
        'Sound off here',
        `The volume below is 0, ${silent} This screen is also muted until 04:00.`,
      ],
      // Longer than any mute there is: chosen on a wrong clock, and over. Nothing is said of it, and there is nothing to undo.
      [{ muted_until: NOW + 5 * 3_600_000 }, [builtin], 'Sound on', 'An alert on Nocturne screens makes its sound here.'],
      [{ muted_until: NOW - 1 }, [builtin], 'Sound on', 'An alert on Nocturne screens makes its sound here.'],
      [{}, [night], 'Quiet hours', `Quiet now: Night shift until 07:00 (critical alerts still sound). ${off}`],
      [{}, [mute], 'Quiet hours', `Quiet now: Mute until 07:00. ${off}`],
      [
        {},
        [night, screenChannel('shop', { name: 'Workshop' }, { quiet: { from: '00:00', to: '06:00', days: ['sat'], keep: 'none' } })],
        'Quiet hours',
        `Quiet now: Night shift until 07:00 (critical alerts still sound), Workshop until 06:00. ${off}`,
      ],
      [
        {},
        [1, 2, 3].map((n) => screenChannel(`c${n}`, {}, { quiet: { ...quiet, days: ['fri'], keep: 'none' } })),
        'Quiet hours',
        `Quiet now: c1 until 07:00, c2 until 07:00, c3 until 07:00. ${off}`,
      ],
      [
        {},
        [1, 2, 3, 4].map((n) => screenChannel(`c${n}`, {}, { quiet: { ...quiet, days: ['fri'] } })),
        'Quiet hours',
        `All 4 channels this screen listens to are in their quiet hours. ${off}`,
      ],
      [{}, [], 'Nothing rings here', `There is no screen channel, ${strip} Add one, of the kind Screens, in Monitoring → Rules.`],
      [{ listen: [] }, [builtin], 'Nothing rings here', `No channel is ticked below, ${strip}`],
      [{ listen: ['gone'] }, [builtin], 'Nothing rings here', `No channel is ticked below, ${strip}`],
      [
        {},
        [{ ...builtin, enabled: false }],
        'Nothing rings here',
        `Every screen channel is switched off in Monitoring → Rules, ${strip}`,
      ],
      [
        { listen: ['night'] },
        [builtin, { ...night, enabled: false }],
        'Nothing rings here',
        `Every channel ticked below is switched off in Monitoring → Rules, ${strip}`,
      ],
    ];
    activation.use();
    await open();
    for (const [prefs, rows, label, text] of cases) {
      await changeElsewhere(prefs);
      await changeChannels(...rows);
      expect(cardSays()).toEqual([label, text]);
      // What keeps sound back can be undone from here, and only what would sound can be muted.
      expect(Boolean(button('Unmute')), label).toBe(/^Muted|also muted/.test(`${label}${text}`));
      expect(Boolean(button('Mute here')), label).toBe(/^(Sound on|Muted|Quiet hours)/.test(label));
      // The row of the buttons stays without one, or what is below would move from under the pointer that switched sound off.
      expect(card()?.children, label).toHaveLength(2);
      // A list of no channels is not an empty box.
      expect(Boolean(main().querySelector('[aria-label="Screen channels"]')), label).toBe(rows.length > 0);
      // Whatever has to be put right in Monitoring is one press away.
      expect(main().querySelectorAll('a').length).toBeGreaterThan(text.includes('Monitoring') ? 1 : 0);
      for (const link of main().querySelectorAll('a')) expect(link.getAttribute('href')).toBe('/monitoring/rules');
    }

    // Whatever sound does here, an engine that is away tells this screen nothing.
    const { useConnection } = await import('@/api/connection');
    await changeElsewhere({});
    await changeChannels(builtin);
    act(() => useConnection.setState({ state: 'offline' }));
    expect(cardSays()[1]).toBe('An alert on Nocturne screens makes its sound here. The engine is offline: no new alert reaches this screen until it is back.');
    act(() => useConnection.setState({ state: 'online' }));
    expect(cardSays()[1]).toBe('An alert on Nocturne screens makes its sound here.');

    vi.stubGlobal('AudioContext', undefined);
    channels(builtin);
    for (const [desktop, label, text] of [
      [false, 'No sound in this browser', 'This browser cannot play sound from a page.'],
      [true, 'No sound in this window', 'This computer’s web view cannot play sound.'],
    ] as const) {
      await open({ desktop, prefs: {} });
      expect(cardSays()).toEqual([label, `${text} Alerts are shown either way.`]);
      expect(button('Mute here')).toBeUndefined();
    }
  });

  it('mutes and unmutes this screen from the card, which keeps the focus of the button that goes', async () => {
    activation.use();
    await open();
    await click(button('Mute here'));
    await pick('For an hour');
    expect(cardSays()[0]).toBe('Muted until 04:00');
    expect(kept()?.muted_until).toBeGreaterThan(NOW + 3_600_000);
    // A mute ends by itself, and the card says so.
    vi.setSystemTime(NOW + 3_600_000);
    await pass(15_000);
    expect(cardSays()[0]).toBe('Sound on');
    // Also where something else keeps sound back as well.
    await changeElsewhere({ sound: false, muted_until: Date.now() + 60_000 });
    expect(cardSays()[1]).toContain('This screen is also muted until 04:01.');
    await pass(75_000);
    expect(cardSays()[1]).not.toContain('muted');
    expect(button('Unmute')).toBeUndefined();
    await changeElsewhere({});

    // The longest there is, from its first moment to its last.
    for (const [left, muted] of [[4 * 3_600_000, true], [0, false]] as const) {
      await changeElsewhere({ muted_until: Date.now() + left });
      expect(Boolean(button('Unmute'))).toBe(muted);
    }

    await click(button('Mute here'));
    await pick('Until unmuted');
    button('Unmute')?.focus();
    await click(button('Unmute'));
    expect(kept()?.muted_until).toBeNull();
    expect(button('Unmute')).toBeUndefined();
    expect(document.activeElement).toBe(card());
    // The card takes the focus, and is no stop of the Tab key.
    expect(card()?.getAttribute('tabindex')).toBe('-1');
    // One who had left the button by then is left alone.
    await changeElsewhere({ muted_until: 'manual' });
    button('Unmute')?.focus();
    button('Unmute')?.blur();
    await changeElsewhere({});
    expect(button('Unmute')).toBeUndefined();
    expect(document.activeElement).toBe(document.body);
  });

  // ------------------------------------------------------ what it listens to

  it('listens to every channel or to the ticked ones, and one tick away from every one keeps the others', async () => {
    channels(
      screenChannel('builtin.screens'),
      screenChannel(
        'night',
        { name: 'Night shift', min_severity: 'critical' },
        { speak: true, resolved: 'none', quiet: { from: '08:00', to: '20:00', days: ['mon', 'sat'], keep: 'critical' } },
      ),
      screenChannel(
        'shop',
        { name: 'Workshop', min_severity: 'info', enabled: false },
        { quiet: { from: '12:00', to: '12:30', days: ['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun'], keep: 'none' } },
      ),
      { ...screenChannel('mail', { name: 'E-mail', kind: 'email' }), screen: null },
    );
    await open();
    const list = () => [...main().querySelectorAll('[aria-label="Screen channels"] li')].map(words);
    expect(list()).toEqual([
      'Night shiftCritical only · Speaks · Quiet 08:00 to 20:00 on Mon, Sat, but for critical alerts',
      'Nocturne screensHigh and above',
      'WorkshopEvery severity · Quiet 12:00 to 12:30 · Switched off',
    ]);
    expect(main().querySelector('[role="radiogroup"]')?.getAttribute('aria-label')).toBe('What this screen listens to');
    expect(radio('Every screen channel')?.checked).toBe(true);
    const ticks = () => ['Night shift', 'Nocturne screens', 'Workshop'].map((name) => box(name)?.checked);
    expect(ticks()).toEqual([true, true, true]);
    // To choose among them takes none away: what rings changes with the first tick.
    await click(radio('Only those ticked here'));
    expect(kept()?.listen).toEqual(['night', 'builtin.screens', 'shop']);
    expect(ticks()).toEqual([true, true, true]);
    await click(radio('Every screen channel'));

    await click(box('Night shift'));
    expect(radio('Only those ticked here')?.checked).toBe(true);
    expect(kept()?.listen).toEqual(['builtin.screens', 'shop']);
    await click(box('Night shift'));
    // All of them by name is not "every one, also those added later".
    expect(kept()?.listen).toEqual(['night', 'builtin.screens', 'shop']);
    expect(radio('Only those ticked here')?.checked).toBe(true);

    await click(box('Workshop'));
    await click(box('Nocturne screens'));
    expect(kept()?.listen).toEqual(['night']);
    await click(radio('Every screen channel'));
    expect(kept()?.listen).toBe('all');
    // Whoever only looked gets the ticks back.
    await click(radio('Only those ticked here'));
    expect(kept()?.listen).toEqual(['night']);

    // The tick of a deleted channel goes with the next one, and does not come back with the others.
    const [builtin, shop] = [screenChannel('builtin.screens'), screenChannel('shop', { name: 'Workshop' })];
    await changeChannels(builtin, shop);
    expect(cardSays()[0]).toBe('Nothing rings here');
    await click(box('Workshop'));
    expect(kept()?.listen).toEqual(['shop']);
    await click(box('Nocturne screens'));
    await click(radio('Every screen channel'));
    await changeChannels(builtin);
    await click(radio('Only those ticked here'));
    expect(kept()?.listen).toEqual(['builtin.screens']);
  });

  it('one channel among many is found by its name, and ticking it leaves those out of sight alone', async () => {
    channels(...Array.from({ length: 40 }, (_, n) => screenChannel(`c${n}`, { name: n === 27 ? 'Depot Zuid' : `Site ${39 - n}` })));
    await open();
    const shown = () => main().querySelectorAll('[aria-label="Screen channels"] input').length;
    expect(shown()).toBe(40);
    // In the order a person counts in: site 2 comes before site 10.
    const names = [...main().querySelectorAll('[aria-label="Screen channels"] li')].map((row) => words(row).replace('High and above', ''));
    expect(names).toEqual(['Depot Zuid', ...Array.from({ length: 40 }, (_, n) => `Site ${n}`).filter((name) => name !== 'Site 12')]);
    const find = control<HTMLInputElement>('input[type="search"]', 'Find a channel');
    await set(find, ' DEPOT ');
    expect(shown()).toBe(1);
    await click(box('Depot Zuid'));
    expect(kept()?.listen).toHaveLength(39);
    expect(kept()?.listen).not.toContain('c27');
    await set(find, ' harbour ');
    expect(words(main().querySelector('[aria-label="Screen channels"]'))).toBe('No screen channel has “harbour” in its name.');
    // A short list needs no search, and what was looked for hides nothing in it; once it is long again, the field says why it is empty.
    for (const [many, searched, seen] of [[11, ' harbour ', 0], [10, undefined, 10], [12, ' harbour ', 0]] as const) {
      await changeChannels(...Array.from({ length: many }, (_, n) => screenChannel(`c${n}`)));
      expect(control<HTMLInputElement>('input[type="search"]', 'Find a channel')?.value).toBe(searched);
      expect(shown()).toBe(seen);
    }
  });

  it('while the channels are not known nothing is said about them, and no tick can be lost', async () => {
    delete engine.answers['notify.channels.list'];
    await open({ prefs: { listen: ['night', 'shop'] } });
    const loading = () => main().querySelectorAll('[data-shape="block"]').length;
    expect(card()).toBeNull();
    expect(loading()).toBe(1);
    const ticked = 'ticked. They are shown here once the screen channels have been read.';
    expect(words(main())).toContain(`2 channels are ${ticked}`);
    expect(main().querySelector('[aria-label="Screen channels"]')).toBeNull();
    expect(radio('Only those ticked here')?.disabled).toBe(true);
    expect(help('Say alerts aloud')).toBe('An alert is said once, with its first sound, if its channel speaks.');

    engine.answers['notify.channels.list'] = new Error('the database is locked');
    await open();
    const alert = () => words(main().querySelector('[role="alert"]'));
    expect(alert()).toMatch(/^The screen channels could not be read(?! again)/);
    expect(alert()).toContain('the database is locked');
    expect(card()).toBeNull();
    expect(loading()).toBe(0);
    // The rest of the section does not need them.
    await click(toggle('Mark the tab'));
    expect(kept()).toMatchObject({ title_mark: false, listen: ['night', 'shop'] });

    channels(screenChannel('night'));
    await click(button('Try again'));
    expect(main().querySelector('[role="alert"]')).toBeNull();
    expect(cardSays()[0]).toBe('Sound on');
    expect(words(main())).not.toContain(ticked);
    // What was read stays when it cannot be read again, with the time it is from.
    engine.answers['notify.channels.list'] = new Error('the database is locked');
    await emit('monitor.status_changed', { what: 'channel', channel_id: 'night' });
    expect(alert()).toContain('The screen channels could not be read again. They are shown as they were at 03:00:0');
    expect(cardSays()[0]).toBe('Sound on');
    expect(box('night')?.checked).toBe(true);

    // With every channel chosen there are no ticks to speak of.
    delete engine.answers['notify.channels.list'];
    await open({ prefs: {} });
    expect(words(main())).not.toContain(ticked);
  });

  // ------------------------------------------------------------------ sound

  it('a sample plays here at this screen’s volume, also while sound is muted or off, and says where to look when it is not heard', async () => {
    await open({ prefs: { sound: false, muted_until: 'manual' } });
    await set(control<HTMLInputElement>('input', 'Volume'), '40');
    expect(kept()?.volume).toBe(40);
    expect(words(control('input', 'Volume')?.parentElement)).toBe('40%');
    // One press of an arrow key is a step one can hear.
    expect(control<HTMLInputElement>('input', 'Volume')?.step).toBe('5');
    expect(select('Sample')?.value).toBe('siren');
    await set(select('Sample'), 'double');
    await click(button('Play a sample here'));
    expect(audio.frequencies()).toEqual([660, 660]);
    expect(result('Volume')).toBe('Played at 40%. Heard nothing? Check this computer’s own volume, and that this tab is not muted.');
    await set(control<HTMLInputElement>('input', 'Volume'), '0');
    expect(select('Sample')?.value).toBe('double');
    await click(button('Play a sample here'));
    await set(control<HTMLInputElement>('input', 'Volume'), '25');
    expect(result('Volume')).toBe('The volume was 0, so there was nothing to hear.');

    for (const [Context, inBrowser, inDesktop] of [
      [fakeAudio({ allowed: true }).Context, 'and that this tab is not muted.', 'Heard nothing? Check this computer’s own volume.'],
      [
        fakeAudio({ allowed: false }).Context,
        'This browser did not let the page play it. Allow sound for this site in the browser’s own settings, then try again.',
        'This window could not play it. Check this computer’s sound output, then try again.',
      ],
      [undefined, 'This browser cannot play sound from a page.', 'This computer’s web view cannot play sound.'],
    ] as const) {
      vi.stubGlobal('AudioContext', Context);
      for (const [desktop, told] of [[false, inBrowser], [true, inDesktop]] as const) {
        await open({ desktop, prefs: {} });
        await click(button('Play a sample here'));
        await pass(1_100);
        expect(result('Volume').endsWith(told), `${result('Volume')} | ${told}`).toBe(true);
      }
    }
  });

  it('sound without a click says what the browser needs, and goes on saying that it refused', async () => {
    const label = 'Play sound without waiting for a click';
    await open();
    for (const [agent, what] of [
      ['Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0', 'add this site to Allow, under Media autoplay in Edge’s settings; for many computers'],
      ['Chrome/143.0.0.0 Safari/537.36', 'set Sound to Allow in this site’s settings, beside the address; for many computers'],
      ['Gecko/20100101 Firefox/146.0', 'set Autoplay to Allow Audio and Video in Page Info (Ctrl+I), under Permissions.'],
      ['Version/26.0 Safari/605.1.15', 'look for autoplay in its settings for this site.'],
    ] as const) {
      vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(`Mozilla/5.0 (…) ${agent}`);
      await changeElsewhere({});
      expect(help(label)).toContain(`The browser has to allow it: ${what}`);
    }
    await click(toggle(label));
    expect(kept()?.start_without_click).toBe(true);
    // Nothing was refused yet: it was not asked for when this page loaded.
    expect(help(label)).toContain('It takes effect when this page next loads.');

    // The browser allows it: sound is on, and nobody has clicked.
    activation = fakeActivation();
    Object.defineProperty(navigator, 'userActivation', { value: activation, configurable: true });
    await open();
    expect(cardSays()[0]).toBe('Sound on');
    expect(help(label)).toContain('It takes effect when this page next loads.');

    vi.stubGlobal('navigator', Object.assign(Object.create(navigator) as Navigator, { getAutoplayPolicy: () => 'disallowed' }));
    await open({ at: '/settings/screen' });
    expect(cardSays()[1]).toBe('This browser does not allow sound before a click here, although this screen asked for it. Alerts are shown either way.');
    expect(help(label)).toMatch(/^This browser did not allow it when this page loaded\. .* Then load this page again\.$/);
    await click(button('Turn on sound here'));
    expect(cardSays()[0]).toBe('Sound on');
    // The click ended the wait, not the refusal: the next load waits again. Nor has it gone when one comes back to the section.
    expect(help(label)).toMatch(/^This browser did not allow it when this page loaded\./);
    await click(control('a', 'General'));
    expect(card()).toBeNull();
    await click(control('a', 'This screen'));
    expect(help(label)).toMatch(/^This browser did not allow it when this page loaded\./);
    // Whoever gives it up is told no more of it.
    await click(toggle(label));
    expect(help(label)).toContain('It takes effect when this page next loads.');
  });

  it('says so where the tabs of this browser cannot agree on which of them plays', async () => {
    await open();
    expect(words(main())).not.toContain('each one with Nocturne open makes the sound');
    vi.stubGlobal('BroadcastChannel', undefined);
    await open();
    expect(words(main())).toContain('This browser gives its tabs no way to agree on which of them plays, so each one with Nocturne open makes the sound. Keep one open.');
  });

  // ----------------------------------------------------------------- speech

  it('lists only voices that speak on this computer, and says why when there is none', async () => {
    const why = 'offers no voice that speaks on this computer itself, and Nocturne never sends an alert to an online one.';
    const about = 'Only voices that speak on this computer itself: an online one would be sent the words.';
    const online = voice('Google UK English Female', 'en-GB', false);
    const local = [voice('Anna', 'de-DE'), voice('Samantha', 'en_US'), voice('Daniel', 'en-GB'), voice('Arthur', 'en-GB'), voice('Aaron', 'en-US')];
    speaks([online, ...local]);
    await open();
    // By language, and those of one language by name.
    const all = ['Automatic (Samantha)', 'Arthur (en-GB)', 'Daniel (en-GB)', 'Aaron (en-US)', 'Samantha (en-US)', 'Anna (de-DE)'];
    const groups = () => [...(select('Voice')?.querySelectorAll('optgroup') ?? [])].map((group) => [group.label, group.children.length]);
    expect(groups()).toEqual([['English', 4], ['Other languages', 1]]);
    for (const [chosen, voiceURI] of [['voice:Anna', 'voice:Anna'], ['', null]] as const) {
      await set(select('Voice'), chosen);
      expect(kept()?.voice).toBe(voiceURI);
      expect(select('Voice')?.value).toBe(chosen);
      expect(options('Voice')).toEqual(all);
      expect(help('Voice')).toBe(about);
    }

    // Voices come late, however long the page has been open: none yet is not none, and the one chosen is not gone.
    await pass(60_000);
    const there = [online];
    const late = speaks(there);
    await open({ prefs: { voice: 'voice:Daniel' } });
    expect(help('Say alerts aloud')).not.toContain(why);
    expect(select('Voice')).toBeUndefined();
    there.push(voice('Daniel', 'en-GB'));
    act(() => void late.synthesis.dispatchEvent(new Event('voiceschanged')));
    expect(options('Voice')).toEqual(['Automatic (Daniel)', 'Daniel (en-GB)']);
    expect(groups()).toEqual([['English', 1]]);
    expect(help('Voice')).toBe(about);

    for (const desktop of [false, true]) {
      speaks([online]);
      await open({ desktop });
      await pass(1_600);
      expect(help('Say alerts aloud')).toContain(why);
      expect(help('Say alerts aloud')).toContain(desktop ? 'This computer’s web view' : 'This browser');
      expect(toggle('Say alerts aloud')).toMatchObject({ checked: false, disabled: true });
      expect(select('Voice')).toBeUndefined();
      expect(kept()?.speech ?? true).toBe(true);
    }

    vi.stubGlobal('speechSynthesis', undefined);
    await open();
    expect(help('Say alerts aloud')).toBe('This browser cannot speak, so nothing is said on this screen.');
  });

  it('says which channels speak here, and that nothing is said while sound is off', async () => {
    const [builtin, night] = [screenChannel('builtin.screens'), screenChannel('night', { name: 'Night shift' }, { speak: true })];
    const none = 'None of the channels that ring here speaks. Turn on Speak for one in Monitoring → Rules.';
    const said = 'An alert on Night shift is said once, with its first sound.';
    channels(builtin, night);
    await open();
    expect(help('Say alerts aloud')).toBe(said);
    await changeChannels(builtin, { ...night, enabled: false });
    expect(help('Say alerts aloud')).toBe(none);
    await changeChannels(builtin, night);
    expect(help('Say alerts aloud')).toBe(said);
    await click(box('Night shift'));
    expect(help('Say alerts aloud')).toBe(none);
    for (const off of [{ sound: false }, { volume: 0 }]) {
      await changeElsewhere(off);
      expect(help('Say alerts aloud')).toBe('Nothing is said while sound is off on this screen.');
    }
    expect(toggle('Say alerts aloud')?.checked).toBe(true);
    await click(toggle('Say alerts aloud'));
    expect(kept()?.speech).toBe(false);
    expect(toggle('Say alerts aloud')?.checked).toBe(false);
  });

  it('of a channel without a sound the page promises none, and none comes', async () => {
    const none = { critical: 'none', high: 'none', medium: 'none', low: 'none', info: 'none' } as const;
    for (const [resolved, facts, heard] of [
      // As every new channel has it: the end of an alert has a sound of its own.
      ['chime', 'Sounds only for resolved alerts · Speaks', ['Resolved: Device down.']],
      ['none', 'Makes no sound', []],
    ] as const) {
      const speech = speaks([voice('Daniel', 'en-GB')]);
      channels(screenChannel('builtin.screens', {}, { speak: true, sounds: none, resolved }));
      activation.use();
      await open();
      expect(words(main().querySelector('[aria-label="Screen channels"] li'))).toBe(`Nocturne screensHigh and above · ${facts}`);
      expect(cardSays()[1]).toBe('An alert on Nocturne screens is shown here without a sound: its channel has None for it.');
      expect(help('Say alerts aloud')).toBe(
        'An alert on Nocturne screens is not said here: it is said with its sound, and its channel has None for it.',
      );
      // And so it is.
      const before = audio.notes.length;
      await emit('alerts.changed', { alert: firing(), notification: 'firing' });
      await pass(10_000);
      expect(document.querySelector('section[aria-label="Alerts that need attention"]')).not.toBeNull();
      expect([audio.notes.length - before, speech.lines]).toEqual([0, []]);
      await emit('alerts.changed', { alert: { ...firing(), state: 'resolved' }, notification: 'resolved' });
      await pass(10_000);
      expect(audio.notes.length > before).toBe(heard.length > 0);
      expect(speech.lines).toEqual(heard);
    }
    // One that speaks and sounds beside it is the only one named.
    const night = screenChannel('night', { name: 'Night shift' }, { speak: true });
    channels(screenChannel('builtin.screens', {}, { speak: true, sounds: none }), night);
    await open();
    expect(help('Say alerts aloud')).toBe('An alert on Night shift is said once, with its first sound.');
  });

  it('the voice called automatic is the one an alert is said with', async () => {
    const speech = speaks([voice('Anna', 'de-DE'), voice('Samantha', 'en_US'), voice('Daniel', 'en')]);
    channels(screenChannel('builtin.screens', {}, { speak: true }));
    activation.use();
    await open();
    expect(options('Voice')[0]).toBe('Automatic (Samantha)');
    await emit('alerts.changed', { alert: firing(), notification: 'firing' });
    await pass(10_000);
    expect(speech.lines).toEqual(['Critical alert: Device down.']);
    expect(speech.utterances[0]?.voice?.name).toBe('Samantha');
  });

  it('hear it here says the test line with that voice at this volume, and a voice that stays silent is told', async () => {
    const speech = speaks([voice('Samantha', 'en-US'), voice('Anna', 'de-DE')]);
    // Asked for, it is heard also where sound is switched off.
    await open({ prefs: { sound: false, voice: 'voice:Anna', volume: 40 } });
    await click(button('Hear it here'));
    expect(speech.lines).toEqual(['This is a test of the screen channel Nocturne screens. No device is in trouble.']);
    expect(speech.utterances[0]).toMatchObject({ voice: { name: 'Anna' }, lang: 'de-DE', volume: 0.4 });
    expect(result('Voice')).toContain('Said at 40%.');
    // It waits its turn behind an alert's line, and cuts none short.
    expect(speech.cancelled).toBe(0);
    // Where nothing rings there is no channel to name.
    await click(box('Nocturne screens'));
    await click(button('Hear it here'));
    expect(speech.lines[1]).toBe('This is a test of a screen channel. No device is in trouble.');

    const silent = speaks([voice('Samantha', 'en-US')], { endless: true });
    await open();
    // The voice chosen is no longer on this computer.
    expect(help('Voice')).toBe('The voice chosen here is no longer on this computer, so the automatic one speaks. Choose another.');
    expect(select('Voice')?.selectedOptions[0]).toMatchObject({ textContent: 'The voice chosen before', disabled: true });
    await click(button('Hear it here'));
    expect(silent.utterances[0]?.voice?.name).toBe('Samantha');
    await pass(14_000);
    expect(result('Voice')).toBe('');
    await pass(1_500);
    expect(result('Voice')).toBe('This voice did not speak. Choose another one.');

    // An alert that waits behind it changes nothing about that.
    Object.assign(silent.synthesis, { speaking: false, pending: true });
    await click(button('Hear it here'));
    expect(result('Voice')).toBe('');
    await pass(15_000);
    expect(result('Voice')).toBe('This voice did not speak. Choose another one.');

    // Behind alerts that take longer to say than that, it waits its turn: until they have been said, or for a minute.
    Object.assign(silent.synthesis, { speaking: true });
    for (const said of [true, false]) {
      await click(button('Hear it here'));
      await pass(44_000);
      expect(button('Hear it here')?.getAttribute('aria-busy')).toBe('true');
      expect(result('Voice')).toBe('');
      Object.assign(silent.synthesis, { pending: !said });
      await pass(1_500);
      expect(result('Voice')).toBe(said ? 'This voice did not speak. Choose another one.' : '');
      Object.assign(silent.synthesis, { pending: true });
      await pass(15_000);
      expect(result('Voice')).toBe('This voice did not speak. Choose another one.');
    }

    // One that speaks and never says that it has ended was heard.
    await click(button('Hear it here'));
    act(() => silent.utterances.at(-1)?.onstart?.(new Event('start') as SpeechSynthesisEvent));
    await pass(14_000);
    expect(result('Voice')).toContain('Said at 40%.');

    // One that fails is told at once; one cut short, by a mute for one, did nothing wrong.
    for (const [error, told] of [
      ['synthesis-failed', /^This voice did not speak\./],
      ['interrupted', /^Said at 40%\./],
      // It was called off before it began: nothing was heard, and that is nobody's fault.
      ['canceled', /^$/],
    ] as const) {
      await click(button('Hear it here'));
      act(() => silent.utterances.at(-1)?.onerror?.({ error } as SpeechSynthesisErrorEvent));
      await pass(20);
      expect(result('Voice'), error).toMatch(told);
      expect(button('Hear it here')?.getAttribute('aria-busy')).not.toBe('true');
    }
  });

  it('what one voice did is not said of the next', async () => {
    const speech = speaks([voice('Samantha', 'en-US'), voice('Daniel', 'en-GB')], { endless: true });
    await open();
    await click(button('Hear it here'));
    await pass(15_000);
    expect(result('Voice')).toBe('This voice did not speak. Choose another one.');
    await set(select('Voice'), 'voice:Daniel');
    expect(result('Voice')).toBe('');
    await click(button('Hear it here'));
    act(() => speech.utterances.at(-1)?.onend?.(new Event('end') as SpeechSynthesisEvent));
    await pass(20);
    expect(result('Voice')).toContain('Said at 70%.');
  });

  // ---------------------------------------------------------- notifications

  it('shows one browser notification on request, and says why there is none', async () => {
    const { shown, made } = notifies('granted');
    await open({ prefs: { browser_notifications: true } });
    await click(button('Show one here'));
    expect(shown).toEqual([
      { title: 'Nocturne test notification', body: 'A test of the screen channel Nocturne screens. No device is in trouble.' },
    ]);
    expect(result('Browser notifications')).toBe('One is on its way.');
    // A click on it does what a click on an alert's does: it brings Nocturne forward.
    const focus = vi.spyOn(window, 'focus').mockImplementation(() => {});
    made[0]?.onclick?.();
    expect(focus).toHaveBeenCalledTimes(1);
    expect(made[0]?.close).toHaveBeenCalledTimes(1);
    expect(help('Browser notifications')).toContain('System → Notifications');
    await click(toggle('Browser notifications'));
    expect(kept()?.browser_notifications).toBe(false);
    expect(button('Show one here')).toBeUndefined();
    // Switched off, or taken back in the browser's own settings: none is on its way any more.
    expect(result('Browser notifications')).toBe('');
    await click(toggle('Browser notifications'));
    expect(result('Browser notifications')).toBe('');
    await click(button('Show one here'));
    expect(result('Browser notifications')).toBe('One is on its way.');
    notifies('denied');
    await act(async () => void window.dispatchEvent(new Event('focus')));
    expect(help('Browser notifications')).toContain('This browser was told to show none for this site.');
    expect(result('Browser notifications')).toBe('');

    // Chrome on Android has the API and refuses the constructor.
    vi.stubGlobal('Notification', Object.assign(function () { throw new TypeError('Illegal constructor'); }, { permission: 'granted' }));
    await open({ prefs: { browser_notifications: true } });
    await click(button('Show one here'));
    expect(result('Browser notifications')).toBe('This browser shows notifications only for installed applications, so this page cannot show any.');

    const { asked } = notifies('denied');
    await open();
    expect(help('Browser notifications')).toContain('This browser was told to show none for this site.');
    expect(asked).not.toHaveBeenCalled();
    // Allowed in the browser's own settings, it is noticed when the page is back, and a question that was closed is forgotten.
    notifies('default').asked.mockResolvedValue('default');
    await open();
    await click(button('Allow browser notifications…'));
    expect(result('Browser notifications')).toBe('The browser’s question was closed without an answer.');
    notifies('granted');
    await act(async () => void window.dispatchEvent(new Event('focus')));
    expect(toggle('Browser notifications')).toBeDefined();
    expect(result('Browser notifications')).toBe('');

    vi.stubGlobal('Notification', undefined);
    await open();
    expect(help('Browser notifications')).toBe('None here: this browser has no notifications for pages.');
    expect(toggle('Browser notifications')).toBeUndefined();
  });

  // --------------------------------------------------- a sound of one's own

  it('a sound of one’s own is kept, played, replaced with its severities, and removed after a question', async () => {
    const files = keepsFiles();
    await open();
    expect(help('Sound file')).toBe('None yet. At most 15 seconds and 2 MiB. This browser keeps a copy, which never leaves it.');
    expect(box('Critical')).toBeUndefined();
    expect(button('Remove…')).toBeUndefined();
    // The button opens the browser's own chooser, whose field is not shown a second time.
    const field = main().querySelector<HTMLInputElement>('input[type="file"]');
    const opened = vi.fn();
    field?.addEventListener('click', opened);
    await click(button('Choose a sound…'));
    expect(opened).toHaveBeenCalledTimes(1);
    expect(field?.hidden).toBe(true);
    expect(field?.getAttribute('accept')?.split(',')).toEqual(expect.arrayContaining(['audio/*', '.ogg']));
    await choose(soundFile('gong.ogg', '2.4'));
    expect(kept()?.own_sound).toEqual({ name: 'gong.ogg', bytes: 3, duration_ms: 2_400, severities: ['critical', 'high'] });
    expect(files()).toBe(1);
    expect(help('Sound file')).toBe('gong.ogg: 2.4s, 3 B. This browser keeps a copy, which never leaves it.');

    await click(button('Play it here'));
    await pass(50);
    expect(audio.buffers).toHaveLength(1);
    expect(result('Sound file')).toContain('Played at 70%.');

    await click(box('High'));
    await click(box('Info'));
    expect(kept()?.own_sound?.severities).toEqual(['critical', 'info']);
    expect(result('Sound file')).toContain('Played at 70%.');
    await choose(soundFile('horn.wav', '12'));
    expect(kept()?.own_sound).toEqual({ name: 'horn.wav', bytes: 2, duration_ms: 12_000, severities: ['critical', 'info'] });
    // That one was played says nothing of the other.
    expect(result('Sound file')).toBe('');
    await click(button('Play it here'));
    await pass(50);
    expect(result('Sound file')).toContain('Played at 70%.');
    await click(box('Critical'));
    await click(box('Info'));
    expect(help('Plays for')).toBe('No severity is ticked, so it never plays.');
    await click(box('Info'));
    await click(box('Critical'));
    expect(kept()?.own_sound?.severities).toEqual(['critical', 'info']);
    expect(help('Plays for')).toBe('Everything else keeps its channel’s sound: other severities, resolved alerts and tests.');
    expect(box('Info')?.closest('[role="group"]')?.getAttribute('aria-label')).toBe('Severities it plays for');

    await click(button('Remove…'));
    expect(words(document.querySelector('[aria-modal="true"]'))).toContain('Remove “horn.wav”?');
    await answer('Cancel');
    expect(kept()?.own_sound?.name).toBe('horn.wav');
    await click(button('Remove…'));
    await answer('Remove');
    await pass(50);
    expect(kept()?.own_sound).toBeNull();
    expect(files()).toBe(0);
    expect(button('Choose a sound…')).toBeDefined();
    expect(button('Play it here')).toBeUndefined();
    expect(result('Sound file')).toBe('');
  });

  it('a file that cannot be used is refused with why, and the sound there was stays', async () => {
    await open();
    await choose(soundFile('gong.ogg', '2.4'));
    for (const [file, why] of [
      [soundFile('notes.txt', 'no sound'), 'This browser cannot play “notes.txt”. Choose a sound in a format it plays, such as WAV, MP3 or Ogg.'],
      [soundFile('song.mp3', '185'), '“song.mp3” lasts 185 s; a sound of your own can last at most 15 s.'],
      [soundFile('big.wav', new Uint8Array(3 * 1024 * 1024)), '“big.wav” is 3 MiB; a sound of your own can be at most 2 MiB.'],
    ] as const) {
      await choose(file);
      expect(help('Sound file')).toBe(why);
      expect(kept()?.own_sound?.name).toBe('gong.ogg');
    }
    await choose(soundFile('horn.wav', '3'));
    expect(help('Sound file')).toContain('horn.wav: 3s');

    // Fifteen seconds take a moment to decode: the button says so, and takes no second file meanwhile.
    let decoded: (sound: { duration: number }) => void = () => {};
    vi.stubGlobal('OfflineAudioContext', class { decodeAudioData = () => new Promise((done) => void (decoded = done)); });
    await choose(soundFile('slow.flac', '15'));
    expect(button('Choose another…')?.getAttribute('aria-busy')).toBe('true');
    // The new file comes with the ticks there were: one made now would be lost.
    expect(box('Info')?.disabled).toBe(true);
    await act(async () => {
      decoded({ duration: 15 });
      await vi.advanceTimersByTimeAsync(50);
    });
    expect(button('Choose another…')?.hasAttribute('aria-busy')).toBe(false);
    expect(box('Info')?.disabled).toBe(false);
    expect(kept()?.own_sound?.name).toBe('slow.flac');
  });

  it('a browser that would not keep the file, or not delete it, is told apart from one that did', async () => {
    keepsFiles('commit');
    await open();
    await choose(soundFile('gong.ogg', '2.4'));
    expect(help('Sound file')).toBe('This browser would not keep the sound: it may have no room left for this page.');
    expect(kept()?.own_sound ?? null).toBeNull();
    expect(button('Play it here')).toBeUndefined();

    keepsFiles('request');
    await open({ prefs: { own_sound: { ...GONG, severities: ['critical'] } } });
    await click(button('Remove…'));
    await answer('Remove');
    await pass(50);
    // It rings no more, which is what was asked; the copy left behind is told.
    expect(kept()?.own_sound).toBeNull();
    expect(help('Sound file')).toBe('Your sound is no longer used, but this browser would not delete the file it kept.');
    expect(button('Choose a sound…')).toBeDefined();
  });

  it('says so where files are not kept, and where the one kept no longer plays', async () => {
    for (const removedFirst of [false, true]) {
      keepsFiles();
      await open({ prefs: { own_sound: { ...GONG, severities: ['critical'] } } });
      // The browser has thrown its copy away; the page finds out when it is played.
      await click(button('Play it here'));
      await pass(50);
      expect(result('Sound file')).toBe('It could not be played. Choose the file again.');
      expect(help('Sound file')).toContain('This browser no longer has “gong.ogg”');
      if (removedFirst) {
        await click(button('Remove…'));
        await answer('Remove');
        await pass(50);
      }
      // The very same file, as asked: that the last one did not play is no news of it.
      await choose(soundFile('gong.ogg', '2.4'.padEnd(GONG.bytes)));
      expect(kept()?.own_sound).toMatchObject({ ...GONG, severities: removedFirst ? ['critical', 'high'] : ['critical'] });
      expect(help('Sound file')).toContain('gong.ogg: 2.4s');
      expect(result('Sound file')).toBe('');
    }

    vi.stubGlobal('indexedDB', undefined);
    for (const [desktop, keeper] of [
      [true, 'installation does not keep files for this page'],
      [false, 'browser does not keep files for this page (a private window may not)'],
    ] as const) {
      // One chosen before can still be taken away.
      await open({ desktop, prefs: { own_sound: { ...GONG, severities: ['critical'] } } });
      await click(button('Remove…'));
      await answer('Remove');
      await pass(50);
      expect(kept()?.own_sound).toBeNull();
      expect(words(main())).toContain(`This ${keeper}, so a sound of your own cannot be used here.`);
      expect(button('Choose a sound…')).toBeUndefined();
    }
  });
});
