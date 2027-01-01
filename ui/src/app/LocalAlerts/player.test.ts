/**
 * What the room hears: one sound and one line at a time, a person's own sound
 * where they asked for it — and never silence because that sound could not be
 * read. Through a running screen where what matters is when, through the
 * player alone where what matters is which.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BurstItem } from './burst';
import { fakeAudio, fakeSpeech, LOCAL_VOICE } from './fakes.fixture';
import { firing, screenChannel, screenHarness, T0 } from './harness.fixture';
import { createPlayer, LINE_WAIT_MS, OWN_SOUND_WAIT_MS } from './player';
import { createSpeaker } from './speech';
import { createOutput } from './synth';

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(T0);
});

afterEach(() => {
  vi.useRealTimers();
});

const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms);

const GONG = { duration: 12 } as AudioBuffer;
const CHOSEN = { name: 'gong.ogg', bytes: 48_000, duration_ms: 12_000, severities: ['critical' as const] };

function item(patch: Partial<BurstItem>): BurstItem {
  return { key: 'a:0', alertId: 'a', slot: 0, kind: 'firing', severity: 'critical', sound: 'siren', stage: 'firing', own: false, line: null, ...patch };
}

const FRENCH = { voiceURI: 'Test French', lang: 'fr-FR', localService: true };

/** The player with an audio context that runs. */
async function player(ownSound: () => Promise<AudioBuffer | null> = async () => null) {
  const audio = fakeAudio({ allowed: true });
  const context = new audio.Context();
  await context.resume();
  const output = createOutput(context);
  const speech = fakeSpeech([LOCAL_VOICE, FRENCH], { endless: true });
  const made = createPlayer({ gate: { output: () => output }, speaker: createSpeaker(speech.apis), ownSound });
  const play = (sound: BurstItem | null, alerts: string[] | null, line: string | null = null) => {
    const answers = alerts && new Set(alerts);
    made.play({ sound, soundFor: answers, line, lineFor: answers }, { volume: 70, voice: null });
  };
  return { audio, speech, player: made, play };
}

describe("a person's own sound", () => {
  it("replaces the channel's for the severities ticked, and never sounds where the channel's sound is none", async () => {
    const channels = [
      screenChannel('builtin.screens', {}, { sounds: { critical: 'siren', high: 'alarm', medium: 'none', low: 'none', info: 'none' } }),
    ];
    const own = { ...CHOSEN, severities: ['critical' as const, 'medium' as const] };
    const screen = screenHarness({ desktop: true, channels, prefs: { own_sound: own }, ownSound: async () => GONG });
    screen.start();
    await pass(0);
    screen.announce(firing({ severity: 'medium' }));
    await pass(3_000);
    expect(screen.audio.buffers).toEqual([]);
    screen.announce(firing({ severity: 'high' }));
    await pass(3_000);
    expect(screen.frequencies()).toEqual([880, 880, 880]);
    expect(screen.audio.buffers).toEqual([]);
    screen.announce(firing({ severity: 'critical' }));
    await pass(3_000);
    expect(screen.audio.buffers).toMatchObject([{ duration: 12, until: null }]);
    expect(screen.sirens()).toBe(0);
  });

  it("that cannot be read, or not in time, leaves the channel's sound", async () => {
    for (const ownSound of [
      // No longer decodes, or no longer there.
      async () => null,
      async () => {
        throw new DOMException('gone', 'UnknownError');
      },
      // The browser's database never answers.
      () => new Promise<AudioBuffer | null>(() => {}),
    ]) {
      const { audio, play } = await player(ownSound);
      play(item({ own: true }), ['a']);
      await pass(OWN_SOUND_WAIT_MS);
      expect(audio.frequencies()).toEqual([960, 770, 960, 770, 960, 770, 960, 770]);
      expect(audio.buffers).toEqual([]);
    }
  });

  it('that comes too late, or for an alert already answered, does not sound', async () => {
    let answer: (buffer: AudioBuffer) => void = () => {};
    const late = await player(() => new Promise((resolve) => (answer = resolve)));
    late.play(item({ own: true }), ['a']);
    await pass(OWN_SOUND_WAIT_MS);
    answer(GONG);
    await pass(0);
    expect(late.audio.buffers).toEqual([]);

    const answered = await player(() => new Promise((resolve) => (answer = resolve)));
    answered.play(item({ own: true }), ['a']);
    answered.player.answered('a');
    answer(GONG);
    await pass(OWN_SOUND_WAIT_MS);
    expect(answered.audio.buffers).toEqual([]);
    expect(answered.audio.notes).toEqual([]);
  });
});

describe('one sound at a time', () => {
  it('a sound still playing gives way to the next, unless it is for something worse', async () => {
    const { audio, player: made, play } = await player(async () => GONG);
    play(item({ own: true }), ['a']);
    await pass(5_000);
    // Something less serious, five seconds into a twelve second gong: the gong stands for both.
    play(item({ key: 'b:0', alertId: 'b', severity: 'high', sound: 'alarm' }), ['b']);
    expect(audio.frequencies()).toEqual([]);
    made.answered('a');
    expect(audio.buffers).toMatchObject([{ until: null }]);
    // Just as serious: the new one is heard, alone.
    play(item({ key: 'c:0', alertId: 'c' }), ['c']);
    expect(audio.buffers[0]?.until).toBeCloseTo(5.03);
    expect(audio.frequencies()).toHaveLength(8);
    // Once it is over, anything sounds again.
    await pass(3_000);
    play(item({ key: 'd:0', alertId: 'd', severity: 'low', sound: 'chime' }), ['d']);
    expect(audio.frequencies().slice(8)).toEqual([1046.5, 1318.51]);
  });

  it('so does one still being read from the database', async () => {
    let answer: (buffer: AudioBuffer) => void = () => {};
    const reading = () => new Promise<AudioBuffer>((resolve) => (answer = resolve));
    const same = await player(reading);
    same.play(item({ own: true }), ['a']);
    same.play(item({ key: 'b:0', alertId: 'b' }), ['b']);
    answer(GONG);
    await pass(OWN_SOUND_WAIT_MS);
    expect([same.audio.frequencies().length, same.audio.buffers.length]).toEqual([8, 0]);

    const worse = await player(reading);
    worse.play(item({ own: true }), ['a']);
    worse.play(item({ key: 'b:0', alertId: 'b', severity: 'high', sound: 'alarm' }), ['b']);
    answer(GONG);
    await pass(OWN_SOUND_WAIT_MS);
    expect([worse.audio.frequencies().length, worse.audio.buffers.length]).toEqual([0, 1]);
  });

  it('anything sounds after one that was stopped in the middle, however serious that was', async () => {
    const { audio, player: made, play } = await player(async () => GONG);
    // Nothing plays yet: an answer and a mute have nothing to stop.
    made.answered('a');
    made.hush();
    play(item({ own: true }), ['a']);
    await pass(3_000);
    made.answered('a');
    play(item({ key: 'b:0', alertId: 'b', severity: 'low', sound: 'chime' }), ['b']);
    expect(audio.frequencies()).toEqual([1046.5, 1318.51]);
    expect(audio.notes[0]?.at).toBeCloseTo(3.03);
  });

  it('the last moment of a sound is left alone, and the next one begins at its end', async () => {
    const { audio, play } = await player();
    play(item({}), ['a']);
    const end = 0.03 + 2;
    // A burst is two seconds and a siren as long: the next one can be due a moment before the end.
    await pass(1_900);
    play(item({ key: 'b:0', alertId: 'b', severity: 'low', sound: 'chime' }), ['b']);
    expect(audio.frequencies().slice(8)).toEqual([1046.5, 1318.51]);
    expect(audio.notes[8]?.at).toBeCloseTo(end);
    expect(audio.notes[7]?.until).toBeCloseTo(end);
    // A person's own sound begins there too.
    const own = await player(async () => GONG);
    own.play(item({}), ['a']);
    await pass(1_900);
    own.play(item({ key: 'b:0', alertId: 'b', own: true }), ['b']);
    await pass(0);
    expect(own.audio.buffers[0]?.at).toBeCloseTo(end);
  });

  it('a test and a resolved notice are not stopped by an answer, and everything is by a mute', async () => {
    const { audio, speech, player: made, play } = await player(async () => GONG);
    play(item({ kind: 'test', alertId: null, severity: null, own: true }), null, 'This is a test.');
    await pass(4_000);
    made.answered('a');
    expect(audio.buffers).toMatchObject([{ until: null }]);
    expect([speech.lines, speech.cancelled]).toEqual([['This is a test.'], 0]);
    made.hush();
    expect(audio.buffers[0]?.until).toBeCloseTo(4.03);
    expect(speech.cancelled).toBe(1);
  });

  it("a line is said in this screen's voice and at its volume, and nothing at all while no sound can play", async () => {
    const speech = fakeSpeech([LOCAL_VOICE, FRENCH]);
    const audio = fakeAudio({ allowed: true });
    const output = createOutput(new audio.Context());
    let runs = false;
    const volumes: number[] = [];
    const gate = {
      output(volume: number) {
        volumes.push(volume);
        return runs ? output : null;
      },
    };
    const made = createPlayer({ gate, speaker: createSpeaker(speech.apis), ownSound: async () => null });
    const burst = { sound: item({}), soundFor: null, line: 'Critical alert: Device down.', lineFor: null };
    made.play(burst, { volume: 30, voice: 'Test French' });
    expect([audio.notes, speech.lines]).toEqual([[], []]);
    runs = true;
    made.play(burst, { volume: 30, voice: 'Test French' });
    await pass(LINE_WAIT_MS);
    expect(speech.utterances).toMatchObject([{ voice: FRENCH, lang: 'fr-FR', volume: 0.3 }]);
    expect(audio.frequencies()).toHaveLength(8);
    expect(volumes).toEqual([30, 30]);
  });

  it('a line waiting behind another is taken back when its alert is answered', async () => {
    const { speech, player: made, play } = await player();
    play(null, ['a'], 'first');
    play(null, ['b'], 'second');
    made.answered('b');
    expect(speech.cancelled).toBe(0);
    made.answered('a');
    expect(speech.lines).toEqual(['first']);
    expect(speech.cancelled).toBe(1);
  });

  it('the line being said is cut when its alert is answered, however many have come since', async () => {
    const { speech, player: made, play } = await player();
    play(null, ['a'], 'first');
    for (const id of ['b', 'c', 'd']) play(null, [id], id);
    made.answered('a');
    expect(speech.cancelled).toBe(1);
    // The newest one waited, and is said now.
    expect(speech.lines).toEqual(['first', 'd']);
  });
});

describe('the line', () => {
  it('is said when its sound has ended, and a long sound of a person’s own is not waited for', async () => {
    const siren = await player();
    siren.play(item({}), ['a'], 'siren');
    await pass(2_000);
    expect(siren.speech.lines).toEqual([]);
    await pass(100);
    expect(siren.speech.lines).toEqual(['siren']);

    // A short one of a person's own is waited for from when it has been read.
    let answer: (buffer: AudioBuffer) => void = () => {};
    const ping = await player(() => new Promise((resolve) => (answer = resolve)));
    ping.play(item({ own: true }), ['a'], 'ping');
    await pass(500);
    answer({ duration: 1 } as AudioBuffer);
    await pass(900);
    expect(ping.speech.lines).toEqual([]);
    await pass(200);
    expect(ping.speech.lines).toEqual(['ping']);

    const gong = await player(async () => GONG);
    gong.play(item({ own: true }), ['a'], 'gong');
    await pass(LINE_WAIT_MS - 1);
    expect(gong.speech.lines).toEqual([]);
    await pass(1);
    expect(gong.speech.lines).toEqual(['gong']);
    // The gong is for something worse and stands for this one too: no second wait for what is not waited for.
    gong.player.hushSpeech();
    gong.play(item({ key: 'b:0', alertId: 'b', severity: 'high', sound: 'alarm' }), ['b'], 'alarm');
    await pass(0);
    expect(gong.speech.lines).toEqual(['gong', 'alarm']);
    expect(gong.audio.buffers).toMatchObject([{ until: null }]);
  });

  it('is said at once without a sound, and when its sound is cut for what nobody has to hear any more', async () => {
    const silent = await player();
    silent.play(null, ['a'], 'silent');
    expect(silent.speech.lines).toEqual(['silent']);

    const { speech, player: made } = await player();
    // The siren is for the alert alone; the line names a resolved one too.
    made.play({ sound: item({}), soundFor: new Set(['a']), line: 'both', lineFor: null }, { volume: 70, voice: null });
    await pass(500);
    made.answered('a');
    await pass(0);
    expect(speech.lines).toEqual(['both']);
    // Nothing of the siren is waited for any more: one timer for each line being said.
    expect(vi.getTimerCount()).toBe(2);
  });
});
