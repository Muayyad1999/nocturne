/**
 * The words that leave the window. The strings are the specification's own
 * table (`docs/dev/spec-local-alerts.md`, "Speech, and the words that leave
 * the window"), which the desktop shell's Rust is tested against too, so the
 * two cannot drift apart without one of them failing.
 *
 * The alerts are synthetic, shaped as `alerts.raise` answered on a running
 * `nocturne-server` (recorded for this delivery's report).
 */

import { describe, expect, it, vi } from 'vitest';
import type { Alert } from '@/api/types/monitor';
import {
  burstLine,
  chooseVoice,
  cleanText,
  createSpeaker,
  notificationWords,
  spokenLine,
  testNotificationWords,
  testSpokenLine,
  TEXT_LIMIT,
  type Said,
  type VoiceInfo,
} from './speech';

function alert(patch: Partial<Alert> = {}): Alert {
  return {
    id: 'x4ft4ap2l5x4ccta',
    rule_id: 'builtin.device_down',
    rule_name: 'Device down',
    device_id: 'd1',
    device: 'CORE-SW1',
    instance: 'Gi1/0/1',
    severity: 'critical',
    state: 'firing',
    title: 'CORE-SW1 is not answering',
    detail: 'no reply to 5 pings from 10.0.0.1',
    value: 100,
    started_at: 1_796_488_073_936,
    last_seen_at: 1_796_488_073_936,
    resolved_at: null,
    acked_at: null,
    acked_by: null,
    ack_note: null,
    snoozed_until: null,
    count: 1,
    muted_by_maintenance: false,
    notified_at: 1_796_488_073_936,
    notify: null,
    lab: false,
    dedup_key: 'rule:builtin.device_down:d1:',
    screens: ['builtin.screens'],
    ...patch,
  };
}

const PLAIN = { include_device: false, include_title: false };
const DEVICE = { include_device: true, include_title: false };
const TITLE = { include_device: false, include_title: true };
const BOTH = { include_device: true, include_title: true };

describe('speech', () => {
  it('the spoken line is severity and rule by default', () => {
    expect(spokenLine(alert(), PLAIN, 'firing')).toBe('Critical alert: Device down.');
    expect(spokenLine(alert(), PLAIN, 'resolved')).toBe('Resolved: Device down.');
    expect(notificationWords(alert(), PLAIN)).toEqual({ title: 'Critical alert', body: 'Device down' });
    expect(spokenLine(alert({ severity: 'high', rule_name: 'Interface down' }), PLAIN, 'firing')).toBe(
      'High alert: Interface down.',
    );
    // A name that ends its own sentence is not given another end.
    expect(spokenLine(alert({ rule_name: 'Is the core down?' }), PLAIN, 'firing')).toBe('Critical alert: Is the core down?');
    // One of which nothing can be said leaves the severity, and where it is.
    expect(spokenLine(alert({ rule_name: '🚨' }), DEVICE, 'firing')).toBe('Critical alert on CORE-SW1.');
    // The table's other rows.
    expect(burstLine(['critical', 'high', 'critical', 'medium', 'low'])).toBe('5 new alerts, 2 critical.');
    expect(burstLine(['high', 'medium', 'low', 'high'], 1)).toBe('4 new alerts. 1 alert resolved.');
    expect(testSpokenLine('Nocturne screens')).toBe(
      'This is a test of the screen channel Nocturne screens. No device is in trouble.',
    );
    expect(testNotificationWords('Nocturne screens')).toEqual({
      title: 'Nocturne test notification',
      body: 'A test of the screen channel Nocturne screens. No device is in trouble.',
    });
  });

  it('the device and the title are in the line and the notification only when the channel includes them', () => {
    const down = alert();
    expect(spokenLine(down, DEVICE, 'firing')).toBe('Critical alert on CORE-SW1: Device down.');
    expect(spokenLine(down, DEVICE, 'resolved')).toBe('Resolved on CORE-SW1: Device down.');
    expect(notificationWords(down, DEVICE)).toEqual({ title: 'Critical alert on CORE-SW1', body: 'Device down' });

    expect(spokenLine(down, TITLE, 'firing')).toBe('Critical alert: CORE-SW1 is not answering.');
    expect(notificationWords(down, TITLE)).toEqual({ title: 'Critical alert', body: 'CORE-SW1 is not answering' });

    for (const words of [PLAIN, TITLE]) {
      expect(notificationWords(down, words).title).not.toContain('CORE-SW1');
      expect(spokenLine(down, words, 'firing').startsWith('Critical alert:')).toBe(true);
    }
    for (const words of [PLAIN, DEVICE]) {
      expect(spokenLine(down, words, 'firing')).not.toContain('not answering');
      expect(notificationWords(down, words).body).not.toContain('not answering');
    }
    expect(spokenLine(down, BOTH, 'firing')).toBe('Critical alert on CORE-SW1: CORE-SW1 is not answering.');
    // An alert raised without a device says nothing about one, whatever the channel includes.
    expect(spokenLine(alert({ device: null }), BOTH, 'firing')).toBe('Critical alert: CORE-SW1 is not answering.');
  });

  it("titles are cut, cleaned and placeholders read as hidden value", () => {
    // A log rule's title is a template filled from the line a device sent.
    const logged = alert({
      title: 'Login failed for admin with password <secret:3> from <b>10.0.0.9</b> & more‮\u0007 🚨',
    });
    const line = spokenLine(logged, TITLE, 'firing');
    expect(line).toBe('Critical alert: Login failed for admin with password hidden value from b 10.0.0.9 /b more.');
    expect(line).not.toMatch(/[<>&‮\u0007]/u);
    expect(cleanText('<hidden> and <secret:12:weak> and <REDACTED>')).toBe('hidden value and hidden value and hidden value');

    const long = alert({ title: `${'x'.repeat(150)} ${'y'.repeat(150)}` });
    const body = notificationWords(long, TITLE).body;
    expect(Array.from(body)).toHaveLength(TEXT_LIMIT);
    expect(cleanText('Zürich-CORE_1 (rack 4): 95%')).toBe('Zürich-CORE_1 (rack 4): 95%');
    // Vowel signs and tone marks are part of their letters: "device down" in Thai and Hindi, whole.
    expect(cleanText('อุปกรณ์ล่ม')).toBe('อุปกรณ์ล่ม');
    expect(cleanText('डिवाइस बंद है')).toBe('डिवाइस बंद है');
    // A device's name goes through the same cleaning.
    expect(notificationWords(alert({ device: 'SW<script>1' }), DEVICE).title).toBe('Critical alert on SW script 1');
  });

  it('the detail, instance, value and note are never said or shown', () => {
    const marked = alert({
      detail: 'DETAIL-MARK',
      instance: 'INSTANCE-MARK',
      value: 987_654,
      ack_note: 'NOTE-MARK',
      dedup_key: 'KEY-MARK',
    });
    const texts = [BOTH, PLAIN, DEVICE, TITLE].flatMap((words) => [
      spokenLine(marked, words, 'firing'),
      spokenLine(marked, words, 'resolved'),
      notificationWords(marked, words).title,
      notificationWords(marked, words).body,
    ]);
    for (const text of texts) {
      for (const mark of ['DETAIL-MARK', 'INSTANCE-MARK', '987', 'NOTE-MARK', 'KEY-MARK']) expect(text).not.toContain(mark);
    }
  });

  it('remote voices are never chosen', () => {
    const google: VoiceInfo = { voiceURI: 'Google US English', lang: 'en-US', localService: false };
    const espeak: VoiceInfo = { voiceURI: 'eSpeak English', lang: 'en-GB', localService: true };
    const french: VoiceInfo = { voiceURI: 'Amélie', lang: 'fr-FR', localService: true };

    expect(chooseVoice([google], null)).toBeNull();
    expect(chooseVoice([google], 'Google US English')).toBeNull();
    expect(chooseVoice([google, french, espeak], 'Google US English')).toBe(espeak);
    expect(chooseVoice([google, french, espeak], null)).toBe(espeak);
    expect(chooseVoice([google, french, espeak], 'Amélie')).toBe(french);
    expect(chooseVoice([google, french], null)).toBe(french);
  });
});

/** A stand-in for `speechSynthesis` that records what it was asked and finishes on demand. */
function fakeSynthesis(voices: VoiceInfo[]) {
  const spoken: SpeechSynthesisUtterance[] = [];
  return {
    spoken,
    apis: {
      synthesis: {
        speak: (utterance: SpeechSynthesisUtterance) => void spoken.push(utterance),
        cancel: () => {},
        getVoices: () => voices as SpeechSynthesisVoice[],
      },
      Utterance: class {
        text: string;
        voice: SpeechSynthesisVoice | null = null;
        lang = '';
        volume = 1;
        onend: (() => void) | null = null;
        onerror: ((event: { error: string }) => void) | null = null;
        constructor(text: string) {
          this.text = text;
        }
      } as unknown as new (text: string) => SpeechSynthesisUtterance,
    },
  };
}

describe('the speaker', () => {
  const local: VoiceInfo = { voiceURI: 'eSpeak English', lang: 'en-GB', localService: true };

  it('says one line at a time, and a newer line replaces the one waiting', () => {
    const fake = fakeSynthesis([local]);
    const speaker = createSpeaker(fake.apis);
    speaker.say('first', { voice: null, volume: 70 });
    speaker.say('second', { voice: null, volume: 70 });
    speaker.say('third', { voice: null, volume: 70 });
    expect(fake.spoken.map((utterance) => utterance.text)).toEqual(['first']);
    expect(fake.spoken[0]?.voice).toBe(local);
    expect(fake.spoken[0]?.volume).toBeCloseTo(0.7);
    fake.spoken[0]?.onend?.(new Event('end') as SpeechSynthesisEvent);
    expect(fake.spoken.map((utterance) => utterance.text)).toEqual(['first', 'third']);
  });

  it('gives up a line the platform refuses or cannot say, and no other; and says nothing without a local voice', () => {
    const fake = fakeSynthesis([local]);
    const broken = createSpeaker(fake.apis);
    broken.say('first', { voice: null, volume: 70 });
    broken.say('second', { voice: null, volume: 70 });
    fake.spoken[0]?.onerror?.({ error: 'not-allowed' } as SpeechSynthesisErrorEvent);
    broken.say('third', { voice: null, volume: 70 });
    fake.spoken[1]?.onerror?.({ error: 'synthesis-failed' } as SpeechSynthesisErrorEvent);
    expect(fake.spoken.map((utterance) => utterance.text)).toEqual(['first', 'second', 'third']);

    const remoteOnly = fakeSynthesis([{ voiceURI: 'Google UK English', lang: 'en-GB', localService: false }]);
    const speaker = createSpeaker(remoteOnly.apis);
    speaker.say('anything', { voice: 'Google UK English', volume: 70 });
    expect(remoteOnly.spoken).toEqual([]);
  });

  it('a line waits for its sound, and keeps its turn while newer ones come', async () => {
    const fake = fakeSynthesis([local]);
    const cancel = vi.spyOn(fake.apis.synthesis, 'cancel');
    const speaker = createSpeaker(fake.apis);
    const sound = () => {
      let over = () => {};
      const after = new Promise<void>((resolve) => (over = resolve));
      return { options: { voice: null, volume: 70, after }, end: async () => (over(), await after) };
    };
    const texts = () => fake.spoken.map((utterance) => utterance.text);
    const [one, two, three] = [sound(), sound(), sound()];
    const first = speaker.say('first', one.options);
    // In a storm a newer burst is there before the sound of this one is over.
    speaker.say('second', two.options);
    speaker.say('third', three.options);
    expect([texts(), first.pending()]).toEqual([[], true]);
    await one.end();
    expect(texts()).toEqual(['first']);
    // The newest is next, once the first has been said and its own sound is over, whichever comes last.
    await two.end();
    fake.spoken[0]?.onend?.(new Event('end') as SpeechSynthesisEvent);
    expect(texts()).toEqual(['first']);
    await three.end();
    expect(texts()).toEqual(['first', 'third']);
    fake.spoken[1]?.onend?.(new Event('end') as SpeechSynthesisEvent);

    // Taken back while it waits for its sound it is never said, and the platform is not told to stop anything.
    for (const giveUp of [() => speaker.stop(), (line: Said) => line.takeBack()]) {
      const silenced = sound();
      const line = speaker.say('silenced', silenced.options);
      giveUp(line);
      await silenced.end();
      expect([texts(), line.pending()]).toEqual([['first', 'third'], false]);
    }
    expect(cancel).not.toHaveBeenCalled();

    // Without a voice when its time has come it holds up nothing.
    const none = fakeSynthesis([]);
    const mute = createSpeaker(none.apis);
    const late = sound();
    const unsaid = mute.say('unsaid', late.options);
    await late.end();
    expect([none.spoken, unsaid.pending()]).toEqual([[], false]);
  });

  it('takes a line back while it is said, while it waits, and not once it is over', () => {
    const fake = fakeSynthesis([local]);
    const cancel = vi.spyOn(fake.apis.synthesis, 'cancel');
    const speaker = createSpeaker(fake.apis);
    const options = { voice: null, volume: 70 };
    const first = speaker.say('first', options);
    const second = speaker.say('second', options);
    second.takeBack();
    expect(cancel).not.toHaveBeenCalled();
    const third = speaker.say('third', options);
    first.takeBack();
    // Cut short, and the one waiting behind it goes on.
    expect(cancel).toHaveBeenCalledTimes(1);
    expect(fake.spoken.map((utterance) => utterance.text)).toEqual(['first', 'third']);
    fake.spoken[1]?.onend?.(new Event('end') as SpeechSynthesisEvent);
    third.takeBack();
    expect(cancel).toHaveBeenCalledTimes(1);
  });

  it('knows which lines are still to be heard', () => {
    const fake = fakeSynthesis([local]);
    const speaker = createSpeaker(fake.apis);
    const [first, second, third] = ['first', 'second', 'third'].map((text) => speaker.say(text, { voice: null, volume: 70 }));
    // The third took the place of the second, which nobody will hear.
    expect([first, second, third].map((line) => line?.pending())).toEqual([true, false, true]);
    fake.spoken[0]?.onend?.(new Event('end') as SpeechSynthesisEvent);
    expect([first, third].map((line) => line?.pending())).toEqual([false, true]);
    speaker.stop();
    expect(third?.pending()).toBe(false);
  });

  it('is not held up for good by an engine that never says a line has ended', () => {
    vi.useFakeTimers();
    const fake = fakeSynthesis([local]);
    const cancel = vi.spyOn(fake.apis.synthesis, 'cancel');
    const speaker = createSpeaker(fake.apis);
    speaker.say('Critical alert: Device down.', { voice: null, volume: 70 });
    speaker.say('High alert: Interface down.', { voice: null, volume: 70 });
    vi.advanceTimersByTime(3_000);
    expect(fake.spoken).toHaveLength(1);
    vi.advanceTimersByTime(2_000);
    // Its queue is emptied first, or the next line would wait behind the stuck one.
    expect(cancel).toHaveBeenCalledTimes(1);
    expect(fake.spoken.map((utterance) => utterance.text)).toEqual(['Critical alert: Device down.', 'High alert: Interface down.']);
    // A late word about the first line does not end the second.
    fake.spoken[0]?.onerror?.({ error: 'canceled' } as unknown as SpeechSynthesisErrorEvent);
    speaker.say('third', { voice: null, volume: 70 });
    expect(fake.spoken).toHaveLength(2);
    vi.useRealTimers();
  });

  it('a line that is over does not cut a later one short, and none is said twice', () => {
    vi.useFakeTimers();
    const fake = fakeSynthesis([local]);
    const cancel = vi.spyOn(fake.apis.synthesis, 'cancel');
    const speaker = createSpeaker(fake.apis);
    const options = { voice: null, volume: 70 };
    speaker.say('first', options);
    speaker.say('second', options);
    vi.advanceTimersByTime(3_000);
    fake.spoken[0]?.onend?.(new Event('end') as SpeechSynthesisEvent);
    // The first one's time limit, four seconds after it began, went with it.
    vi.advanceTimersByTime(3_000);
    fake.spoken[1]?.onend?.(new Event('end') as SpeechSynthesisEvent);
    expect(cancel).not.toHaveBeenCalled();
    expect(fake.spoken.map((utterance) => utterance.text)).toEqual(['first', 'second']);

    speaker.say('stopped', options);
    speaker.say('never said', options);
    vi.advanceTimersByTime(3_000);
    speaker.stop();
    // A long line is given the time it takes: a hundred characters are twelve seconds.
    const long = 'x'.repeat(100);
    speaker.say(long, options);
    vi.advanceTimersByTime(11_000);
    expect(cancel).toHaveBeenCalledTimes(1);
    fake.spoken[3]?.onend?.(new Event('end') as SpeechSynthesisEvent);
    expect(fake.spoken.map((utterance) => utterance.text)).toEqual(['first', 'second', 'stopped', long]);
    // With nothing of its own to stop, it leaves the voice to who else uses it: the settings try one.
    speaker.stop();
    expect(cancel).toHaveBeenCalledTimes(1);
    vi.useRealTimers();
  });

  it('asks for the voices as soon as it is made: a browser loads them only when asked', () => {
    const fake = fakeSynthesis([local]);
    const voices = vi.spyOn(fake.apis.synthesis, 'getVoices');
    createSpeaker(fake.apis);
    expect(voices).toHaveBeenCalledTimes(1);
    // No speech in this browser, or half of it.
    for (const missing of [{ synthesis: undefined, Utterance: undefined }, { synthesis: undefined }, { Utterance: undefined }]) {
      const none = createSpeaker({ ...fake.apis, ...missing });
      expect(none.say('anything', { voice: null, volume: 70 }).pending()).toBe(false);
      expect(() => none.stop()).not.toThrow();
    }
  });
});
