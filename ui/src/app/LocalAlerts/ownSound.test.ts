/**
 * A sound of one's own: what is refused and why, and what is kept. The
 * decoder stands in for an `OfflineAudioContext` (Node has none); the bytes
 * of each "file" say what it decodes to.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useConnection } from '@/api/connection';
import { fakeAudio, fakeIndexedDb, fakeStorage } from './fakes.fixture';
import {
  canKeepOwnSound,
  keepOwnSound,
  ownSoundBuffer,
  removeOwnSound,
  saveOwnSound,
  useOwnSoundProblem,
  type OwnSoundApis,
  type SoundFile,
  type StoredSound,
} from './ownSound';
import { DEFAULT_PREFS, getThisScreen, reloadThisScreen, setThisScreen } from './prefs';

beforeEach(() => {
  vi.stubGlobal('localStorage', fakeStorage());
  reloadThisScreen();
});

afterEach(() => {
  setThisScreen({ ...DEFAULT_PREFS });
  vi.unstubAllGlobals();
});

/** A "file" whose content is the duration it decodes to, in seconds, or `garbage`. */
function file(name: string, content: string, size?: number): SoundFile {
  const bytes = new TextEncoder().encode(content);
  return { name, size: size ?? bytes.byteLength, arrayBuffer: async () => bytes.buffer.slice(0) as ArrayBuffer };
}

async function decode(bytes: ArrayBuffer): Promise<{ duration: number }> {
  const text = new TextDecoder().decode(bytes);
  if (text === 'garbage') throw new DOMException('Unable to decode audio data', 'EncodingError');
  return { duration: Number(text) };
}

function apis(): OwnSoundApis & { kept: StoredSound[] } {
  const kept: StoredSound[] = [];
  return {
    kept,
    decode,
    store: {
      put: async (record) => void kept.push(record),
      get: async () => kept.at(-1) ?? null,
      remove: async () => void kept.splice(0),
    },
  };
}

describe('a sound of your own', () => {
  it('an own sound over two mebibytes or fifteen seconds or that does not decode is refused with why', async () => {
    const browser = apis();

    await expect(keepOwnSound(file('big.wav', '3', 2.5 * 1024 * 1024), ['critical'], browser)).rejects.toThrow(
      '“big.wav” is 2.5 MiB; a sound of your own can be at most 2 MiB.',
    );
    await expect(keepOwnSound(file('long.ogg', '22.4'), ['critical'], browser)).rejects.toThrow(
      '“long.ogg” lasts 22.4 s; a sound of your own can last at most 15 s.',
    );
    // Hardly over it, and still said to be.
    await expect(keepOwnSound(file('big.wav', '3', 2 * 1024 * 1024 + 1), ['critical'], browser)).rejects.toThrow('“big.wav” is 2.1 MiB; ');
    await expect(keepOwnSound(file('long.ogg', '15.001'), ['critical'], browser)).rejects.toThrow('“long.ogg” lasts 15.1 s; ');
    await expect(keepOwnSound(file('notes.txt', 'garbage'), ['critical'], browser)).rejects.toThrow(
      'This browser cannot play “notes.txt”. Choose a sound in a format it plays, such as WAV, MP3 or Ogg.',
    );
    await expect(keepOwnSound(file('empty.wav', '0'), ['critical'], browser)).rejects.toThrow('There is no sound in “empty.wav”.');
    const full = { ...browser, store: { ...browser.store!, put: async () => Promise.reject(new DOMException('full', 'QuotaExceededError')) } };
    await expect(keepOwnSound(file('gong.ogg', '2'), ['critical'], full)).rejects.toThrow(
      'This browser would not keep the sound: it may have no room left for this page.',
    );
    await expect(keepOwnSound(file('gong.ogg', '2'), ['critical'], { ...browser, store: null })).rejects.toThrow(
      'This browser does not keep files for this page (a private window may not), so a sound of your own cannot be kept here.',
    );
    expect(browser.kept).toEqual([]);
    expect(getThisScreen().own_sound).toBeNull();

    // In the desktop application there is no browser to speak of.
    useConnection.setState({ transport: 'tauri' });
    await expect(keepOwnSound(file('notes.txt', 'garbage'), ['critical'], browser)).rejects.toThrow('This window cannot play “notes.txt”.');
    await expect(keepOwnSound(file('gong.ogg', '2'), ['critical'], full)).rejects.toThrow(
      'This window would not keep the sound: it may have no room left.',
    );
    await expect(keepOwnSound(file('gong.ogg', '2'), ['critical'], { ...browser, store: null })).rejects.toThrow(
      'This window does not keep files, so a sound of your own cannot be kept here.',
    );
    useConnection.setState({ transport: null });

    // Exactly the limits are allowed.
    const info = await keepOwnSound(file('gong.ogg', '15', 2 * 1024 * 1024), ['critical', 'high'], browser);
    expect(info).toEqual({ name: 'gong.ogg', bytes: 2, duration_ms: 15_000, severities: ['critical', 'high'] });
    expect(browser.kept).toHaveLength(1);
    expect(getThisScreen().own_sound).toEqual(info);
  });

  it('is decoded once, and again when another tab of this browser chose another file', async () => {
    const browser = apis();
    const audio = fakeAudio({ allowed: true });
    const context = new audio.Context();
    const decode = vi.spyOn(context, 'decodeAudioData');
    expect(await ownSoundBuffer(context, browser)).toBeNull();
    expect(useOwnSoundProblem.getState().problem).toBeNull();

    const gong = await keepOwnSound(file('gong.ogg', '15'), ['critical'], browser);
    expect(await ownSoundBuffer(context, browser)).toEqual({ duration: 0.002 });
    await ownSoundBuffer(context, browser);
    expect(decode).toHaveBeenCalledTimes(1);

    // The settings in another tab: the file first, then the choice, which reaches this tab through the storage.
    await browser.store?.put({ bytes: new TextEncoder().encode('12.34').buffer as ArrayBuffer, info: { ...gong, name: 'horn.ogg', bytes: 5 } });
    setThisScreen({ own_sound: { ...gong, name: 'horn.ogg', bytes: 5 } });
    expect(await ownSoundBuffer(context, browser)).toEqual({ duration: 0.005 });
    expect(decode).toHaveBeenCalledTimes(2);

    // Made louder and chosen again: the same name, the same size, the same length, another sound. The other tabs hear
    // of it only when the choice they share changes.
    const choice = () => localStorage.getItem('nocturne.screen');
    for (const times of [3, 4, 5]) {
      const before = choice();
      await keepOwnSound(file('horn.ogg', '12.34'), ['critical'], browser);
      expect(choice()).not.toBe(before);
      await ownSoundBuffer(context, browser);
      expect(decode).toHaveBeenCalledTimes(times);
    }

    // Taken away in another tab, and one that looks the same chosen there.
    const horn = getThisScreen().own_sound!;
    setThisScreen({ own_sound: null });
    setThisScreen({ own_sound: horn });
    await ownSoundBuffer(context, browser);
    expect(decode).toHaveBeenCalledTimes(6);
  });

  it('that no longer decodes, or that the browser threw away, is null, and the settings can say why', async () => {
    const browser = apis();
    const audio = fakeAudio({ allowed: true });
    await keepOwnSound(file('gong.ogg', '2'), ['critical'], browser);
    const context = new audio.Context();
    vi.spyOn(context, 'decodeAudioData').mockRejectedValue(new DOMException('no', 'EncodingError'));
    expect(await ownSoundBuffer(context, browser)).toBeNull();
    expect(useOwnSoundProblem.getState().problem).toBe("“gong.ogg” no longer plays in this browser, so the channel's sound plays instead.");

    await browser.store?.remove();
    expect(await ownSoundBuffer(new audio.Context(), browser)).toBeNull();
    expect(useOwnSoundProblem.getState().problem).toBe(
      "This browser no longer has “gong.ogg”, so the channel's sound plays instead. Choose the file again.",
    );

    // It could not be read, which does not say that it is gone: it is asked for again the next time.
    const reloaded = new audio.Context();
    vi.spyOn(browser.store!, 'get').mockRejectedValueOnce(new DOMException('busy', 'UnknownError'));
    await keepOwnSound(file('bell.ogg', '2'), ['critical'], browser);
    expect(await ownSoundBuffer(reloaded, browser)).toBeNull();
    expect(useOwnSoundProblem.getState().problem).toBe("This browser could not read “bell.ogg” just now, so the channel's sound plays instead.");
    expect(await ownSoundBuffer(reloaded, browser)).toEqual({ duration: 0.001 });
    expect(useOwnSoundProblem.getState().problem).toBeNull();

    // Another file, or none: nothing is wrong with it any more — also when it was chosen in another tab.
    await keepOwnSound(file('horn.ogg', '2'), ['critical'], browser);
    expect(useOwnSoundProblem.getState().problem).toBeNull();
    useOwnSoundProblem.setState({ problem: 'It no longer plays.' });
    expect(await ownSoundBuffer(new audio.Context(), browser)).toEqual({ duration: 0.001 });
    expect(useOwnSoundProblem.getState().problem).toBeNull();
    useOwnSoundProblem.setState({ problem: 'It no longer plays.' });
    await removeOwnSound();
    expect(getThisScreen().own_sound).toBeNull();
    expect(useOwnSoundProblem.getState().problem).toBeNull();
  });
});

describe("this browser's own database", () => {
  const Offline = class {
    decodeAudioData = decode;
  };
  const chosen = file('gong.ogg', '2') as File;
  /** What a page that has just been loaded plays: nothing decoded for its audio yet. */
  const afterReload = () => ownSoundBuffer(new (fakeAudio({ allowed: true }).Context)());

  it('keeps the file over a reload, until it is taken away', async () => {
    expect(canKeepOwnSound()).toBe(false);
    const { count, databases, stores, indexedDB } = fakeIndexedDb();
    vi.stubGlobal('indexedDB', indexedDB);
    vi.stubGlobal('OfflineAudioContext', Offline);
    expect(canKeepOwnSound()).toBe(true);
    const info = await saveOwnSound(chosen, ['critical']);
    expect(info).toEqual({ name: 'gong.ogg', bytes: 1, duration_ms: 2_000, severities: ['critical'] });
    // Where the specification says it is kept.
    expect([[...databases], [...stores.keys()]]).toEqual([['nocturne.screen 1'], ['sound']]);
    expect(await afterReload()).toEqual({ duration: 0.001 });
    await removeOwnSound();
    // Another tab that has not heard of it yet.
    setThisScreen({ own_sound: info });
    expect(await afterReload()).toBeNull();
    // One left open would keep a later version of the page from opening its own.
    expect(count.closed).toBe(count.opened);
  });

  it('that does not open, or has no room left, is said to be the reason, and keeps nobody waiting', async () => {
    vi.stubGlobal('OfflineAudioContext', Offline);
    for (const refuses of ['open', 'blocked', 'request', 'commit'] as const) {
      vi.stubGlobal('indexedDB', fakeIndexedDb(refuses).indexedDB);
      await expect(saveOwnSound(chosen, ['critical'])).rejects.toThrow('This browser would not keep the sound: it may have no room left for this page.');
      expect(getThisScreen().own_sound).toBeNull();
    }
    setThisScreen({ own_sound: { name: 'gong.ogg', bytes: 1, duration_ms: 2_000, severities: ['critical'] } });
    await expect(removeOwnSound()).rejects.toThrow('Your sound is no longer used, but this browser would not delete the file it kept.');
    expect(getThisScreen().own_sound).toBeNull();
  });
});
