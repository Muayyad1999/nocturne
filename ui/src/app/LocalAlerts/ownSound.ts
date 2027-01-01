/**
 * A person's own sound (`docs/dev/spec-local-alerts.md`, "A person's own
 * sound"). On this screen it replaces the channel's sound for the severities
 * the person ticked, and never sounds where the channel's sound is `none`.
 *
 * The file is read in the browser, decoded with an `OfflineAudioContext` —
 * which needs no click and no running audio — to prove it plays, and kept in
 * this browser's IndexedDB (database `nocturne.screen`, store `sound`,
 * version 1): at most 2 MiB and 15 s. It is played from those bytes through
 * the screen's own gain node, never loaded from a URL, so no
 * content-security policy has to change. It never leaves the browser.
 */

import { create } from 'zustand';
import { useConnection } from '@/api/connection';
import type { Severity } from '@/api/types/monitor';
import { getThisScreen, setThisScreen, usePrefsStore } from './prefs';
import type { OwnSoundInfo } from './types';

export const OWN_SOUND_MAX_BYTES = 2 * 1024 * 1024;
export const OWN_SOUND_MAX_MS = 15_000;

export const OWN_SOUND_DB = { name: 'nocturne.screen', store: 'sound', version: 1, key: 'own' } as const;

/** What is kept: the file's bytes, and what the settings show of it. */
export interface StoredSound {
  bytes: ArrayBuffer;
  info: OwnSoundInfo;
}

export interface SoundStore {
  put(record: StoredSound): Promise<void>;
  get(): Promise<StoredSound | null>;
  remove(): Promise<void>;
}

export interface OwnSoundApis {
  /** Decodes the bytes without a click: an `OfflineAudioContext`'s `decodeAudioData`. */
  decode: (bytes: ArrayBuffer) => Promise<{ duration: number }>;
  /** Where the sound is kept, or null where this browser keeps nothing for the page. */
  store: SoundStore | null;
}

/** The part of a `File` this reads. */
export type SoundFile = Pick<File, 'name' | 'size' | 'arrayBuffer'>;

/** What plays and keeps the sound, as the person knows it: in the desktop application there is no browser to speak of. */
const here = () => (useConnection.getState().transport === 'tauri' ? 'window' : 'browser');

const noStore = () =>
  `This ${here() === 'window' ? 'window does not keep files' : 'browser does not keep files for this page (a private window may not)'}, so a sound of your own cannot be kept here.`;

/** What is over a limit, rounded up to tenths of its unit: a byte too many must not read as the limit itself. */
function over(value: number, one: number, unit: string): string {
  return `${Math.ceil((value * 10) / one) / 10}\u00a0${unit}`;
}

/**
 * Proves a file can be a sound of one's own and answers its bytes and length.
 * Rejects with an `Error` whose message is the sentence to show.
 */
export async function checkOwnSound(file: SoundFile, apis: OwnSoundApis): Promise<{ bytes: ArrayBuffer; duration_ms: number }> {
  if (file.size > OWN_SOUND_MAX_BYTES) {
    throw new Error(`“${file.name}” is ${over(file.size, 1024 * 1024, 'MiB')}; a sound of your own can be at most 2 MiB.`);
  }
  const bytes = await file.arrayBuffer();
  let duration: number;
  try {
    // `decodeAudioData` takes the buffer it is given away; the copy is what is decoded.
    ({ duration } = await apis.decode(bytes.slice(0)));
  } catch {
    throw new Error(
      `This ${here()} cannot play “${file.name}”. Choose a sound in a format it plays, such as WAV, MP3 or Ogg.`,
    );
  }
  const durationMs = Math.round(duration * 1000);
  if (!(durationMs > 0)) throw new Error(`There is no sound in “${file.name}”.`);
  if (durationMs > OWN_SOUND_MAX_MS) {
    throw new Error(`“${file.name}” lasts ${over(durationMs, 1000, 's')}; a sound of your own can last at most 15 s.`);
  }
  return { bytes, duration_ms: durationMs };
}

const looks = ({ name, bytes, duration_ms }: OwnSoundInfo): string => JSON.stringify([name, bytes, duration_ms]);

/** Checks the file, keeps it, and makes it this screen's own sound. */
export async function keepOwnSound(file: SoundFile, severities: readonly Severity[], apis: OwnSoundApis): Promise<OwnSoundInfo> {
  if (!apis.store) throw new Error(noStore());
  const { bytes, duration_ms } = await checkOwnSound(file, apis);
  const info: OwnSoundInfo = { name: file.name, bytes: bytes.byteLength, duration_ms, severities: [...severities] };
  const before = getThisScreen().own_sound;
  // Made louder and chosen again, it may look the same in every way, and still has to be told apart.
  if (before && looks(before) === looks(info)) info.again = (before.again ?? 0) + 1;
  try {
    await apis.store.put({ bytes, info });
  } catch {
    throw new Error(`This ${here()} would not keep the sound: it may have no room left${here() === 'browser' ? ' for this page' : ''}.`);
  }
  setThisScreen({ own_sound: info });
  useOwnSoundProblem.setState({ problem: null });
  return info;
}

// ---------------------------------------------------------------- IndexedDB

function request<T>(req: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

function openDatabase(idb: IDBFactory): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const open = idb.open(OWN_SOUND_DB.name, OWN_SOUND_DB.version);
    // Only when this browser has no such database yet: there has been one version of it.
    open.onupgradeneeded = () => void open.result.createObjectStore(OWN_SOUND_DB.store);
    open.onsuccess = () => resolve(open.result);
    open.onerror = () => reject(open.error);
    open.onblocked = () => reject(new Error('IndexedDB is held open by an older version of this page'));
  });
}

/** The store in this browser's IndexedDB. */
export function indexedDbStore(idb: IDBFactory): SoundStore {
  const run = async <T>(mode: IDBTransactionMode, work: (store: IDBObjectStore) => IDBRequest<T>): Promise<T> => {
    const db = await openDatabase(idb);
    try {
      const transaction = db.transaction(OWN_SOUND_DB.store, mode);
      const result = await request(work(transaction.objectStore(OWN_SOUND_DB.store)));
      // Whatever keeps a transaction from being kept, no room left included, ends in `abort`.
      await new Promise<void>((resolve, reject) => {
        transaction.oncomplete = () => resolve();
        transaction.onabort = () => reject(transaction.error);
      });
      return result;
    } finally {
      db.close();
    }
  };
  return {
    async put(record) {
      await run('readwrite', (store) => store.put(record, OWN_SOUND_DB.key));
    },
    async get() {
      const found = await run('readonly', (store): IDBRequest<StoredSound | undefined> => store.get(OWN_SOUND_DB.key));
      return found ?? null;
    },
    async remove() {
      await run('readwrite', (store) => store.delete(OWN_SOUND_DB.key));
    },
  };
}

/** This browser's decoder and store. */
export function browserOwnSoundApis(): OwnSoundApis {
  const scope = globalThis as {
    indexedDB?: IDBFactory;
    OfflineAudioContext?: new (channels: number, length: number, sampleRate: number) => OfflineAudioContext;
  };
  const Offline = scope.OfflineAudioContext;
  let store: SoundStore | null = null;
  try {
    if (scope.indexedDB) store = indexedDbStore(scope.indexedDB);
  } catch {
    // A browser told to keep nothing for this site may refuse even to be asked.
  }
  return {
    decode: (bytes) => {
      if (!Offline) return Promise.reject(new Error('no Web Audio'));
      return new Offline(1, 1, 44_100).decodeAudioData(bytes);
    },
    store,
  };
}

/** Whether this browser can keep a file for the page at all; where it cannot, the settings say so. */
export function canKeepOwnSound(): boolean {
  return browserOwnSoundApis().store !== null;
}

/** Keeps `file` as this screen's own sound for `severities`. Rejects with the sentence to show. */
export function saveOwnSound(file: File, severities: readonly Severity[]): Promise<OwnSoundInfo> {
  return keepOwnSound(file, severities, browserOwnSoundApis());
}

/**
 * Forgets this screen's own sound: the channels' sounds play again from the
 * moment this is called. Rejects with the sentence to show when the browser
 * would not delete the file.
 */
export async function removeOwnSound(): Promise<void> {
  const { store } = browserOwnSoundApis();
  setThisScreen({ own_sound: null });
  useOwnSoundProblem.setState({ problem: null });
  try {
    await store?.remove();
  } catch {
    throw new Error(`Your sound is no longer used, but this ${here()} would not delete the file it kept.`);
  }
}

// ------------------------------------------------------------------ playing

/**
 * Why the stored sound is not played, when it is not: a file that no longer
 * decodes, or that this browser has thrown away, falls back to the channel's
 * sound, and the settings say why.
 */
export const useOwnSoundProblem = create<{ problem: string | null }>(() => ({ problem: null }));

let decoded: { context: BaseAudioContext; file: string; buffer: Promise<AudioBuffer | null> } | null = null;

// Taken away, in this tab or another: a file chosen later may look the same.
usePrefsStore.subscribe(({ prefs }) => {
  if (!prefs.own_sound) decoded = null;
});

/**
 * This screen's own sound, decoded for `context`, or null — when there is
 * none, or when it does not play (then the channel's sound does).
 *
 * Decoded once and kept while this screen's choice stays the same file: the
 * settings may be open in another tab of this browser, and what is chosen
 * there reaches this one through the choices they share.
 */
export function ownSoundBuffer(context: BaseAudioContext, apis: Pick<OwnSoundApis, 'store'> = browserOwnSoundApis()): Promise<AudioBuffer | null> {
  const chosen = getThisScreen().own_sound;
  if (!chosen) return Promise.resolve(null);
  const file = `${looks(chosen)} ${chosen.again}`;
  if (decoded?.context === context && decoded.file === file) return decoded.buffer;
  const reading: NonNullable<typeof decoded> = { context, file, buffer: Promise.resolve(null) };
  reading.buffer = (async () => {
    let stored: StoredSound | null | undefined;
    try {
      stored = await apis.store?.get();
    } catch {
      // It may be there all the same, so nobody is told to choose it again,
      // and the next alert asks for it again.
      if (decoded === reading) decoded = null;
      useOwnSoundProblem.setState({
        problem: `This ${here()} could not read “${chosen.name}” just now, so the channel's sound plays instead.`,
      });
      return null;
    }
    if (!stored) {
      useOwnSoundProblem.setState({
        problem: `This ${here()} no longer has “${chosen.name}”, so the channel's sound plays instead. Choose the file again.`,
      });
      return null;
    }
    try {
      const sound = await context.decodeAudioData(stored.bytes.slice(0));
      useOwnSoundProblem.setState({ problem: null });
      return sound;
    } catch {
      useOwnSoundProblem.setState({
        problem: `“${stored.info.name}” no longer plays in this ${here()}, so the channel's sound plays instead.`,
      });
      return null;
    }
  })();
  decoded = reading;
  return reading.buffer;
}
