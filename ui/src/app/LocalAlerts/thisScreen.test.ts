/**
 * This screen's own choices: what is kept, what is refused, and what the
 * sound state says about them.
 */

import { afterEach, describe, expect, it, vi } from 'vitest';
import { useConnection } from '@/api/connection';
import type { ChannelRow, ScreenSettings } from '@/api/types/monitor';
import { fakeActivation, fakeAudio, fakeStorage, fullStorage } from './fakes.fixture';
import { DEFAULT_PREFS, getThisScreen, mutedNow, parsePrefs, PREFS_KEY, reloadThisScreen, setThisScreen } from './prefs';
import { askForBrowserNotifications, muteThisScreen, soundState, unmuteThisScreen } from './thisScreen';
import type { ThisScreenPrefs } from './types';

afterEach(() => {
  vi.unstubAllGlobals();
  vi.doUnmock('./ownSound');
});

describe('this screen', () => {
  it('prefs of an unknown shape fall back to the defaults', () => {
    const mine: ThisScreenPrefs = {
      ...DEFAULT_PREFS,
      listen: ['builtin.screens'],
      volume: 35,
      voice: 'eSpeak English',
      muted_until: 'manual',
      own_sound: { name: 'gong.ogg', bytes: 48_000, duration_ms: 2_400, severities: ['critical'] },
    };
    expect(parsePrefs(mine)).toEqual(mine);
    expect(parsePrefs(DEFAULT_PREFS)).toEqual(DEFAULT_PREFS);

    const without = (field: string) => ({ ...mine, [field]: undefined });
    const soundWith = (patch: object) => ({ ...mine, own_sound: { ...mine.own_sound, ...patch } });
    for (const odd of [
      null,
      'loud',
      [],
      ...Object.keys(mine).map(without),
      ...Object.keys(mine.own_sound ?? {}).map((field) => soundWith({ [field]: undefined })),
      soundWith({ severities: ['critical', 'loud'] }),
      soundWith({ severities: 'critical' }),
      { ...mine, own_sound: 'gong.ogg' },
      { ...mine, v: 2 },
      { ...mine, volume: '35' },
      { ...mine, volume: 140 },
      { ...mine, volume: -1 },
      { ...mine, listen: ['builtin.screens', 7] },
      { ...mine, listen: 'some' },
      { ...mine, muted_until: 'forever' },
      { ...mine, sound: 'yes' },
    ]) {
      expect(parsePrefs(odd), JSON.stringify(odd)).toEqual(DEFAULT_PREFS);
    }

    // What a browser has kept is read the same way.
    const storage = fakeStorage();
    vi.stubGlobal('localStorage', storage);
    storage.setItem(PREFS_KEY, JSON.stringify(mine));
    reloadThisScreen();
    expect(getThisScreen()).toEqual(mine);
    storage.setItem(PREFS_KEY, '{"v":1,"listen":"all","sound":"maybe"}');
    reloadThisScreen();
    expect(getThisScreen()).toEqual(DEFAULT_PREFS);
    storage.setItem(PREFS_KEY, 'not json');
    reloadThisScreen();
    expect(getThisScreen()).toEqual(DEFAULT_PREFS);

    // A change keeps the rest, is kept, and cannot leave a shape that would be thrown away.
    setThisScreen({ volume: 150, sound: false });
    expect(getThisScreen()).toMatchObject({ volume: 100, sound: false, title_mark: true });
    expect(JSON.parse(storage.getItem(PREFS_KEY) ?? 'null')).toMatchObject({ v: 1, volume: 100, sound: false });
    setThisScreen(({ volume }) => ({ volume: volume - 100.6 }));
    expect(getThisScreen().volume).toBe(0);
    setThisScreen({ listen: 'some' as never });
    expect(getThisScreen().listen).toBe('all');
    setThisScreen({ volume: undefined });
    expect(getThisScreen().volume).toBe(0);

    // A browser that keeps nothing: the choice holds while the page is open.
    vi.stubGlobal('localStorage', fullStorage());
    setThisScreen({ volume: 20 });
    expect(getThisScreen().volume).toBe(20);
    setThisScreen({ ...DEFAULT_PREFS });
  });
});

describe('a mute', () => {
  it('ends when its time is up, and also when the clock it was chosen on was wrong', () => {
    const now = new Date(2026, 11, 5, 3, 0).getTime();
    const HOUR = 3_600_000;
    const muted = (muted_until: ThisScreenPrefs['muted_until']) => mutedNow({ muted_until }, now);
    expect([null, now - 1, now, now + 1, now + 4 * HOUR].map(muted)).toEqual([false, false, false, true, true]);
    // A computer whose battery is empty started a year ahead, somebody muted it for a quarter of an hour, and its clock was put right.
    expect(muted(now + 365 * 24 * HOUR)).toBe(false);
    expect(muted('manual')).toBe(true);
  });

  it('that is asked for longer than the longest is the longest, not none', () => {
    vi.stubGlobal('localStorage', fakeStorage());
    reloadThisScreen();
    muteThisScreen(24 * 3_600_000);
    expect(mutedNow(getThisScreen(), Date.now())).toBe(true);
    expect(mutedNow(getThisScreen(), Date.now() + 4 * 3_600_000)).toBe(false);
    unmuteThisScreen();
    expect(getThisScreen().muted_until).toBeNull();
  });
});

describe('what the settings ask of this screen', () => {
  /** The page's own gate, made anew over a browser with this audio. */
  async function pageWith(audio: ReturnType<typeof fakeAudio>, activation: ReturnType<typeof fakeActivation>, ownSound: AudioBuffer | null = null) {
    vi.resetModules();
    vi.stubGlobal('AudioContext', audio.Context);
    vi.stubGlobal('navigator', { userActivation: activation });
    vi.stubGlobal('document', new EventTarget());
    vi.stubGlobal('localStorage', fakeStorage());
    // This browser's own database is what `ownSound.test.ts` is about.
    vi.doMock('./ownSound', () => ({ ownSoundBuffer: async () => ownSound }));
    return { ...(await import('./thisScreen')), ...(await import('./prefs')) };
  }

  it('a sample sounds on this screen at its volume, muted or not, and says so when it cannot', async () => {
    const audio = fakeAudio({ allowed: true });
    const activation = fakeActivation();
    const page = await pageWith(audio, activation);
    // Not from a click: the browser would refuse, and say so in its console.
    await expect(page.playSample('siren')).resolves.toBe('waiting_for_click');
    expect(audio.made).toHaveLength(0);
    activation.use();
    page.setThisScreen({ muted_until: 'manual', volume: 50 });
    await expect(page.playSample('double')).resolves.toBe('played');
    expect(audio.frequencies()).toEqual([660, 660]);
    expect(audio.volume()).toBeCloseTo(0.25);
    page.setThisScreen({ volume: 100 });
    // Pressed again while it sounds: it starts over, and does not sound twice at once.
    expect(audio.notes.map((note) => note.until < note.at + 0.119)).toEqual([false, false]);
    await expect(page.playSample('alarm')).resolves.toBe('played');
    expect(audio.notes.map((note) => note.until < note.at + 0.119)).toEqual([true, true, false, false, false]);
    expect(audio.volume()).toBe(1);
    // No sound of one's own was chosen.
    await expect(page.playSample('own')).resolves.toBe('unavailable');
    await expect(page.turnOnSound()).resolves.toBe(true);

    const mine = fakeAudio({ allowed: true });
    const chosen = await pageWith(mine, activation, { duration: 12 } as AudioBuffer);
    await expect(chosen.playSample('own')).resolves.toBe('played');
    expect(mine.buffers).toMatchObject([{ duration: 12, until: null }]);
    await expect(chosen.playSample('siren')).resolves.toBe('played');
    expect(mine.buffers[0]?.until).not.toBeNull();

    const none = await pageWith({ ...fakeAudio({ allowed: true }), Context: undefined as never }, activation);
    await expect(none.playSample('siren')).resolves.toBe('unavailable');
    await expect(none.turnOnSound()).resolves.toBe(false);
  });

  it('permission is asked for only where a browser has notifications, and turns them on only when given', async () => {
    vi.stubGlobal('localStorage', fakeStorage());
    reloadThisScreen();
    let answer: NotificationPermission = 'denied';
    const asked = vi.fn(async () => answer);
    class FakeNotification {
      static permission: NotificationPermission = 'default';
      static requestPermission = asked;
    }
    vi.stubGlobal('isSecureContext', true);
    await expect(askForBrowserNotifications()).resolves.toBe('unavailable');
    vi.stubGlobal('Notification', FakeNotification);
    await expect(askForBrowserNotifications()).resolves.toBe('denied');
    expect(getThisScreen().browser_notifications).toBe(false);
    answer = 'granted';
    await expect(askForBrowserNotifications()).resolves.toBe('granted');
    expect(getThisScreen().browser_notifications).toBe(true);
    expect(asked).toHaveBeenCalledTimes(2);

    // Plain HTTP on a network, and the desktop, whose stand-in is not to be touched.
    vi.stubGlobal('isSecureContext', false);
    await expect(askForBrowserNotifications()).resolves.toBe('unavailable');
    vi.stubGlobal('isSecureContext', true);
    useConnection.setState({ transport: 'tauri' });
    await expect(askForBrowserNotifications()).resolves.toBe('unavailable');
    useConnection.setState({ transport: null });
    expect(asked).toHaveBeenCalledTimes(2);
    setThisScreen({ ...DEFAULT_PREFS });
  });
});

function screenChannel(id: string, patch: Partial<ChannelRow> = {}, screen: Partial<ScreenSettings> = {}): ChannelRow {
  return {
    id,
    name: id,
    kind: 'screen',
    enabled: true,
    min_severity: 'high',
    email: null,
    own_network: false,
    has_secret: false,
    last_sent_at: null,
    last_error: null,
    created_at: 0,
    updated_at: 0,
    builtin: false,
    refused: null,
    locked: false,
    held: 0,
    screen: {
      sounds: { critical: 'siren', high: 'alarm', medium: 'double', low: 'chime', info: 'none' },
      resolved: 'chime',
      repeat_every_s: 60,
      repeat_max: 10,
      repeat_min_severity: 'critical',
      speak: false,
      include_device: false,
      include_title: false,
      system_notification: 'away',
      quiet: null,
      ...screen,
    },
    ...patch,
  };
}

describe('the sound state', () => {
  const running = { state: 'running', reason: null } as const;
  const now = new Date(2026, 11, 5, 3, 0).getTime();

  it('says what keeps sound back, the most telling first', () => {
    const channels = [screenChannel('builtin.screens')];
    const prefs = { ...DEFAULT_PREFS };
    const state = (patch: Partial<Parameters<typeof soundState>[0]>) =>
      soundState({ prefs, desktop: false, gate: running, channels, now, ...patch });

    expect(state({})).toBe('on');
    expect(state({ channels: undefined })).toBe('no_channel');
    expect(state({ channels: [screenChannel('builtin.screens', { enabled: false })] })).toBe('no_channel');
    expect(state({ prefs: { ...prefs, listen: ['night-shift'] } })).toBe('no_channel');
    // The desktop listens to every channel, whatever a browser chose.
    expect(state({ prefs: { ...prefs, listen: ['night-shift'] }, desktop: true })).toBe('on');
    expect(state({ gate: { state: 'unavailable', reason: null } })).toBe('unavailable');
    expect(state({ gate: { state: 'waiting', reason: 'click' } })).toBe('waiting_for_click');
    expect(state({ prefs: { ...prefs, sound: false } })).toBe('off_here');
    expect(state({ prefs: { ...prefs, volume: 0 } })).toBe('off_here');
    expect(state({ prefs: { ...prefs, muted_until: now + 60_000 } })).toBe('muted');
    expect(state({ prefs: { ...prefs, muted_until: now - 60_000 } })).toBe('on');
    expect(state({ prefs: { ...prefs, muted_until: 'manual' }, gate: { state: 'waiting', reason: 'click' } })).toBe('muted');

    const quiet = { from: '22:00', to: '07:00', days: ['fri' as const], keep: 'none' as const };
    expect(state({ channels: [screenChannel('a', {}, { quiet })] })).toBe('quiet_hours');
    // Quiet hours are said only when every channel listened to is in them.
    expect(state({ channels: [screenChannel('a', {}, { quiet }), screenChannel('b')] })).toBe('on');
  });
});
