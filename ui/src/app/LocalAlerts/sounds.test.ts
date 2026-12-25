/**
 * The scores as data, and the renderer against a stand-in audio context. The
 * same scores are rendered for real, in Chromium, by the end-to-end suite
 * (`OfflineAudioContext`: not silent, peak at most half scale, no longer than
 * 2.5 s).
 */

import { describe, expect, it } from 'vitest';
import {
  envelope,
  MAX_LENGTH_S,
  MAX_LEVEL,
  RAMP_DOWN_S,
  RAMP_UP_S,
  RESOLVED_CHIME,
  SCORES,
  scoreFor,
  scoreLength,
  type Note,
} from './sounds';
import { createOutput, playScore, volumeGain } from './synth';

const ALL: [string, readonly Note[]][] = [...Object.entries(SCORES), ['resolved chime', RESOLVED_CHIME]];

function frequencies(notes: readonly Note[]): number[] {
  return notes.map((note) => note.frequency);
}

describe('sounds', () => {
  it('every built-in sound is a score of ramped tones under half scale and two and a half seconds', () => {
    for (const [name, notes] of ALL) {
      expect(notes.length, name).toBeGreaterThan(0);
      expect(scoreLength(notes), name).toBeLessThanOrEqual(MAX_LENGTH_S);
      const ordered = [...notes].sort((a, b) => a.start - b.start);
      ordered.forEach((note, index) => {
        expect(note.level, name).toBeGreaterThan(0);
        expect(note.level, name).toBeLessThanOrEqual(MAX_LEVEL);
        // Band-limited square and sawtooth waves overshoot their level.
        expect(['sine', 'triangle'], name).toContain(note.wave);
        // No two notes sound at once, so the loudest point is the loudest note.
        const next = ordered[index + 1];
        if (next) expect(note.start + note.length, name).toBeLessThanOrEqual(next.start + 1e-9);

        const steps = envelope(note);
        expect(steps[0], name).toEqual({ kind: 'set', at: 0, value: 0 });
        expect(steps[1], name).toEqual({ kind: 'linear', at: RAMP_UP_S, value: note.level });
        const last = steps.at(-1);
        expect(last, name).toEqual({ kind: 'linear', at: note.length, value: 0 });
        const hold = steps.at(-2);
        expect(hold?.kind, name).toBe('set');
        expect(hold?.at, name).toBeCloseTo(note.length - RAMP_DOWN_S, 9);
        expect(hold?.value ?? 1, name).toBeLessThanOrEqual(note.level);
        for (const step of steps) expect(step.value, name).toBeLessThanOrEqual(note.level);
      });
    }

    // What each one is, in the specification's words.
    expect(frequencies(SCORES.siren)).toEqual([960, 770, 960, 770, 960, 770, 960, 770]);
    expect(SCORES.siren.every((note) => note.length === 0.25 && note.wave === 'triangle')).toBe(true);
    expect(scoreLength(SCORES.siren)).toBe(2);
    expect(frequencies(SCORES.alarm)).toEqual([880, 880, 880]);
    expect(SCORES.alarm.map((note) => [note.start, note.length])).toEqual([
      [0, 0.15],
      [0.25, 0.15],
      [0.5, 0.15],
    ]);
    expect(SCORES.double.map((note) => [note.start, note.length, note.frequency])).toEqual([
      [0, 0.12, 660],
      [0.2, 0.12, 660],
    ]);
    const [c6, e6] = frequencies(SCORES.chime);
    expect(c6).toBeCloseTo(1046.5, 1);
    expect(e6).toBeCloseTo(1318.51, 1);
    expect(SCORES.chime.every((note) => note.wave === 'sine' && note.decay)).toBe(true);
    expect(scoreLength(SCORES.chime)).toBeLessThan(1.5);
    expect(frequencies(RESOLVED_CHIME)).toEqual([e6, c6]);
    expect(scoreFor('chime', 'resolved')).toBe(RESOLVED_CHIME);
    expect(scoreFor('siren', 'resolved')).toBe(SCORES.siren);
    expect(scoreFor('none')).toEqual([]);
  });
});

/** Just enough of an audio context to see what the renderer schedules. */
function fakeContext() {
  const events: string[] = [];
  const param = (owner: string) => ({
    _value: 0,
    get value() {
      return this._value;
    },
    set value(next: number) {
      this._value = next;
      events.push(`${owner}.value=${next}`);
    },
    setValueAtTime: (value: number, at: number) => void events.push(`${owner}.set(${value}@${at.toFixed(3)})`),
    linearRampToValueAtTime: (value: number, at: number) => void events.push(`${owner}.ramp(${value}@${at.toFixed(3)})`),
    setTargetAtTime: () => void events.push(`${owner}.target`),
  });
  let oscillators = 0;
  const context = {
    currentTime: 10,
    destination: { name: 'speakers' },
    createGain() {
      return { gain: param('gain'), connect: (to: { name?: string }) => void events.push(`gain->${to.name ?? 'node'}`), disconnect() {} };
    },
    createOscillator() {
      const id = oscillators++;
      return {
        type: 'sine',
        frequency: param(`osc${id}.frequency`),
        onended: null,
        connect: () => {},
        disconnect() {},
        start: (at: number) => void events.push(`osc${id}.start@${at.toFixed(3)}`),
        stop: () => {},
      };
    },
  };
  return { context: context as unknown as BaseAudioContext, events };
}

describe('the renderer', () => {
  it('sets each note’s frequency before it starts, through one gain node at the square of the volume', () => {
    const { context, events } = fakeContext();
    const output = createOutput(context, 70);
    expect(output.gain.gain.value).toBeCloseTo(0.49);
    expect(volumeGain(100)).toBe(1);
    expect(volumeGain(0)).toBe(0);

    const end = playScore(output, SCORES.alarm, 10);
    expect(end).toBeCloseTo(10.65);
    for (const id of [0, 1, 2]) {
      const set = events.indexOf(`osc${id}.frequency.value=880`);
      const start = events.findIndex((event) => event.startsWith(`osc${id}.start@`));
      expect(set).toBeGreaterThanOrEqual(0);
      expect(start).toBeGreaterThan(set);
    }
    expect(events.filter((event) => event.startsWith('osc') && event.includes('.start@'))).toEqual([
      'osc0.start@10.000',
      'osc1.start@10.250',
      'osc2.start@10.500',
    ]);
  });
});
