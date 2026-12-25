/**
 * A sound of one's own: what is refused and why, and what is kept. The
 * decoder stands in for an `OfflineAudioContext` (Node has none); the bytes
 * of each "file" say what it decodes to.
 */

import { afterEach, describe, expect, it, vi } from 'vitest';
import { fakeStorage } from './fakes.fixture';
import { keepOwnSound, type OwnSoundApis, type SoundFile, type StoredSound } from './ownSound';
import { getThisScreen } from './prefs';

afterEach(() => {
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
    vi.stubGlobal('localStorage', fakeStorage());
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
});
