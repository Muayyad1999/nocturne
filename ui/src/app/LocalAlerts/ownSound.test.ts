/**
 * A sound of one's own: what is refused and why, and what is kept. The
 * decoder stands in for an `OfflineAudioContext` (Node has none); the bytes
 * of each "file" say what it decodes to.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fakeAudio, fakeStorage } from './fakes.fixture';
import { canKeepOwnSound, keepOwnSound, ownSoundBuffer, removeOwnSound, useOwnSoundProblem, type OwnSoundApis, type SoundFile, type StoredSound } from './ownSound';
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

function apis(): OwnSoundApis & { kept: StoredSound[] } {
  const kept: StoredSound[] = [];
  return {
    kept,
    decode: async (bytes) => {
      const text = new TextDecoder().decode(bytes);
      if (text === 'garbage') throw new DOMException('Unable to decode audio data', 'EncodingError');
      return { duration: Number(text) };
    },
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
      '“long.ogg” lasts 22.4 s; a sound of your own can last at most 15 s.',
    );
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

    // Taken away, nothing is wrong with it any more. Node keeps no files for a page.
    await removeOwnSound();
    expect(getThisScreen().own_sound).toBeNull();
    expect(useOwnSoundProblem.getState().problem).toBeNull();
    expect(canKeepOwnSound()).toBe(false);
  });
});
