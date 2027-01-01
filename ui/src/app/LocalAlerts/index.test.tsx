// @vitest-environment happy-dom
/**
 * What Settings → This screen and the screen-channel editor build on, read
 * through `index.ts` as they read it, rendered, over a browser whose speech,
 * permissions and storage are stand-ins.
 */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useConnection } from '@/api/connection';
import { browserElection } from './election';
import {
  askForBrowserNotifications,
  chooseVoice,
  MUTE_CHOICES,
  muteThisScreen,
  unmuteThisScreen,
  useElectionMode,
  useLocalVoices,
  useNotificationAccess,
  useThisScreen,
} from './index';

let root: Root | null = null;

/** Renders a hook, and answers what it says now each time it is asked. */
function live<T>(hook: () => T): () => T {
  let value: { said: T } | null = null;
  function Reader() {
    const said = hook();
    value = { said };
    return null;
  }
  root = createRoot(document.createElement('div'));
  act(() => root?.render(<Reader />));
  return () => (value as unknown as { said: T }).said;
}

const VOICE = { voiceURI: 'eSpeak English', lang: 'en-GB', localService: true } as SpeechSynthesisVoice;
const ONLINE = { voiceURI: 'Google UK English', lang: 'en-GB', localService: false } as SpeechSynthesisVoice;

/** Speech whose voices are there only later, as Chromium's are. */
class LateVoices extends EventTarget {
  voices: SpeechSynthesisVoice[] = [];
  getVoices = () => this.voices;
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  vi.unstubAllGlobals();
  useConnection.setState({ transport: null });
  unmuteThisScreen();
});

describe('what the settings read of this screen', () => {
  it('voices that load late are listed once they have, an online one never, and no speech is told from no voice', () => {
    const synthesis = new LateVoices();
    vi.stubGlobal('speechSynthesis', synthesis);
    const voices = live(useLocalVoices);
    expect(voices()).toEqual([]);
    synthesis.voices = [ONLINE, VOICE];
    act(() => void synthesis.dispatchEvent(new Event('voiceschanged')));
    expect(voices()).toEqual([VOICE]);
    expect(chooseVoice(voices() ?? [], null)).toBe(VOICE);
    act(() => root?.unmount());
    synthesis.voices = [];
    synthesis.dispatchEvent(new Event('voiceschanged'));
    expect(voices()).toEqual([VOICE]);

    // Some WebKits have speech and no event for its voices, which are there from the start.
    vi.stubGlobal('speechSynthesis', { getVoices: () => [VOICE] });
    expect(live(useLocalVoices)()).toEqual([VOICE]);
    act(() => root?.unmount());
    vi.stubGlobal('speechSynthesis', undefined);
    expect(live(useLocalVoices)()).toBeNull();
  });

  it('what stands between this screen and a notification is read again when somebody comes back from the browser\'s own settings', async () => {
    const browser: { permission: NotificationPermission } = { permission: 'default' };
    vi.stubGlobal('isSecureContext', false);
    vi.stubGlobal('Notification', browser);
    const access = live(useNotificationAccess);
    expect(access()).toBe('insecure');
    vi.stubGlobal('isSecureContext', true);
    act(() => void window.dispatchEvent(new Event('focus')));
    expect(access()).toBe('default');
    browser.permission = 'denied';
    act(() => void document.dispatchEvent(new Event('visibilitychange')));
    expect(access()).toBe('denied');
    act(() => root?.unmount());

    // Asked for from the settings' button: they need not wait for anything else to say what came of it.
    browser.permission = 'default';
    const asked = live(useNotificationAccess);
    vi.stubGlobal('Notification', Object.assign(browser, { requestPermission: async () => (browser.permission = 'granted') }));
    await act(async () => void (await askForBrowserNotifications()));
    expect(asked()).toBe('granted');
    const added = [vi.spyOn(window, 'removeEventListener'), vi.spyOn(document, 'removeEventListener')];
    act(() => root?.unmount());
    expect(added.map((spy) => spy.mock.calls.map(([type]) => type))).toEqual([['focus'], ['visibilitychange']]);

    vi.stubGlobal('Notification', undefined);
    expect(live(useNotificationAccess)()).toBe('unsupported');
    act(() => root?.unmount());
    // The desktop's stand-in is not looked at, whatever it says.
    useConnection.setState({ transport: 'tauri' });
    vi.stubGlobal('Notification', { permission: 'granted' });
    expect(live(useNotificationAccess)()).toBe('desktop');
  });

  it('a choice made anywhere on the page, or in another tab of this browser, is the choice everywhere on it', () => {
    const prefs = live(useThisScreen);
    expect(prefs()[0].muted_until).toBeNull();
    act(() => muteThisScreen(MUTE_CHOICES[0]?.ms ?? 0));
    expect(prefs()[0].muted_until).toBeGreaterThan(Date.now() + 14 * 60_000);
    act(() => prefs()[1]({ volume: 35 }));
    expect(prefs()[0]).toMatchObject({ volume: 35, muted_until: expect.any(Number) });
    act(() => prefs()[1](({ volume }) => ({ volume: volume * 2 })));
    expect(prefs()[0].volume).toBe(70);

    // Another tab writes, and the browser tells this one.
    const told = (key: string | null) => act(() => void window.dispatchEvent(new StorageEvent('storage', { key })));
    localStorage.setItem('nocturne.screen', JSON.stringify({ ...prefs()[0], volume: 5 }));
    told('nocturne.screen.heard');
    expect(prefs()[0].volume).toBe(70);
    told('nocturne.screen');
    expect(prefs()[0].volume).toBe(5);
    // And tells it of everything at once when the site's data is cleared.
    localStorage.clear();
    told(null);
    expect(prefs()[0]).toMatchObject({ volume: 70, muted_until: null });
  });

  it('how the tabs decide which one plays is told before local alerts have started, too', () => {
    vi.stubGlobal('BroadcastChannel', undefined);
    Object.defineProperty(navigator, 'locks', { value: undefined, configurable: true });
    expect(live(useElectionMode)()).toBe('every_tab');
    act(() => root?.unmount());
    vi.stubGlobal('BroadcastChannel', class {});
    expect(live(useElectionMode)()).toBe('broadcast');
    act(() => root?.unmount());
    Object.defineProperty(navigator, 'locks', { value: {}, configurable: true });
    expect(live(useElectionMode)()).toBe('locks');
    act(() => root?.unmount());
    useConnection.setState({ transport: 'tauri' });
    expect(live(useElectionMode)()).toBe('desktop');
    Object.defineProperty(navigator, 'locks', { value: undefined, configurable: true });
  });

  it('how the tabs decide is told as the browser turned out to allow, once local alerts have tried', async () => {
    const refused = async () => {
      throw new DOMException('denied', 'SecurityError');
    };
    vi.stubGlobal('BroadcastChannel', undefined);
    Object.defineProperty(navigator, 'locks', { value: { request: refused }, configurable: true });
    const mode = live(useElectionMode);
    expect(mode()).toBe('locks');
    const election = await act(async () => browserElection(false));
    await act(async () => election.setCanPlay(true));
    expect(mode()).toBe('every_tab');
    act(() => election.dispose());
    Object.defineProperty(navigator, 'locks', { value: undefined, configurable: true });
  });
});
