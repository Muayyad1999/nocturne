/**
 * The scores as data, and the renderer against a stand-in audio context that
 * keeps what was connected to what and what was asked of it, and when. The
 * same scores are rendered for real, in Chromium, by the end-to-end suite
 * (`OfflineAudioContext`: not silent, peak at most half scale, no longer than
 * 2.5 s).
 */

import { describe, expect, it } from 'vitest';
import type { ScreenSound } from '@/api/types/monitor';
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
import { createOutput, playBuffer, playScore, setVolume, volumeGain } from './synth';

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
    expect(scoreFor('foghorn' as ScreenSound)).toEqual([]);
  });

  it('a struck note fades, and its last ramp starts from where the fade has got to', () => {
    const [struck] = SCORES.chime;
    // 0.4 falling by a factor of e every 0.2 s, from 8 ms to 570 ms.
    const reached = 0.4 * Math.exp(-0.562 / 0.2);
    expect(envelope(struck as Note)).toEqual([
      { kind: 'set', at: 0, value: 0 },
      { kind: 'linear', at: 0.008, value: 0.4 },
      { kind: 'target', at: 0.008, value: 0, timeConstant: 0.2 },
      { kind: 'set', at: 0.57, value: expect.closeTo(reached, 9) },
      { kind: 'linear', at: 0.6, value: 0 },
    ]);
    const [beep] = SCORES.alarm;
    expect(envelope(beep as Note).map((step) => step.kind)).toEqual(['set', 'linear', 'set', 'linear']);
  });
});

/** A node of the stand-in: what it was asked, in order, and where its output goes. */
class FakeNode {
  readonly asked: string[] = [];
  into: FakeNode[] = [];
  onended: (() => void) | null = null;
  type = '';
  buffer: { duration: number } | null = null;
  readonly gain = this.param('gain');
  readonly frequency = this.param('frequency');

  constructor(readonly name: string) {}

  private param(name: string) {
    const ask = (what: string) => void this.asked.push(`${name} ${what}`);
    let value = 1;
    return {
      get value() {
        return value;
      },
      set value(next: number) {
        value = next;
        ask(`= ${next}`);
      },
      setValueAtTime: (to: number, at: number) => ask(`set ${to.toFixed(3)} at ${at.toFixed(3)}`),
      linearRampToValueAtTime: (to: number, at: number) => ask(`ramp ${to.toFixed(3)} at ${at.toFixed(3)}`),
      setTargetAtTime: (to: number, at: number, time: number) => ask(`fade ${to.toFixed(3)} at ${at.toFixed(3)} by ${time}`),
    };
  }

  connect(to: FakeNode) {
    this.into.push(to);
  }
  disconnect() {
    this.into = [];
  }
  start(at: number) {
    this.asked.push(`start ${this.type} at ${at.toFixed(3)}`);
  }
  stop(at: number) {
    this.asked.push(`stop at ${at.toFixed(3)}`);
  }
  /** Every node its sound goes through, on its way. */
  path(): string[] {
    return this.into.flatMap((node) => [node.name, ...node.path()]);
  }
}

function fakeContext() {
  const nodes: FakeNode[] = [];
  const make = (name: string) => () => {
    const node = new FakeNode(name);
    nodes.push(node);
    return node;
  };
  const context = {
    currentTime: 10,
    destination: new FakeNode('speakers'),
    createGain: make('gain'),
    createOscillator: make('oscillator'),
    createBufferSource: make('file'),
  };
  return { context: context as unknown as BaseAudioContext & { currentTime: number }, of: (name: string) => nodes.filter((node) => node.name === name) };
}

describe('the renderer', () => {
  it('plays each note at its moment, with its wave, its ramps and its fade, through one gain node at the square of the volume', () => {
    const { context, of } = fakeContext();
    const output = createOutput(context);
    setVolume(output, 70);
    expect(output.gain.gain.value).toBeCloseTo(0.49);
    expect([-5, 0, 50, 100, 400, Number.NaN].map(volumeGain)).toEqual([0, 0, 0.25, 1, 1, 0]);

    expect(playScore(output, SCORES.alarm, 10).end).toBeCloseTo(10.65);
    // The frequency first: a note that starts without one starts at another.
    expect(of('oscillator').map((node) => node.asked)).toEqual(
      ['10.000', '10.250', '10.500'].map((at) => ['frequency = 880', `start triangle at ${at}`, `stop at ${(Number(at) + 0.15).toFixed(3)}`]),
    );
    const levels = () => of('gain').filter((node) => node.asked[0] === 'gain = 0');
    expect(levels()[1]?.asked).toEqual(['gain = 0', 'gain set 0.000 at 10.250', 'gain ramp 0.450 at 10.258', 'gain set 0.450 at 10.370', 'gain ramp 0.000 at 10.400']);
    for (const node of of('oscillator')) expect(node.path()).toEqual(['gain', 'gain', 'gain', 'speakers']);
    expect(of('gain')[0]).toBe(output.gain);
    expect((output.gain as unknown as FakeNode).path()).toEqual(['speakers']);

    playScore(output, SCORES.chime, 20);
    expect(of('oscillator')[3]?.asked[1]).toBe('start sine at 20.000');
    expect(levels()[3]?.asked.slice(1, 4)).toEqual(['gain set 0.000 at 20.000', 'gain ramp 0.400 at 20.008', 'gain fade 0.000 at 20.008 by 0.2']);
  });

  it('plays a file through the same gain node, a moment from now', () => {
    const { context, of } = fakeContext();
    const playing = playBuffer(createOutput(context), { duration: 12 } as AudioBuffer);
    expect(playing.end).toBeCloseTo(22.03);
    expect(of('file')[0]).toMatchObject({ buffer: { duration: 12 }, asked: ['start  at 10.030'] });
    expect(of('file')[0]?.path()).toEqual(['gain', 'gain', 'speakers']);
  });

  it('ends a sound in the middle on a ramp, so that it does not click, and leaves one that is over alone', () => {
    const { context, of } = fakeContext();
    const playing = playScore(createOutput(context), SCORES.alarm, 10);
    const whole = of('gain')[1];
    context.currentTime = 10.3;
    playing.stop();
    expect(whole?.asked).toEqual(['gain set 1.000 at 10.300', 'gain ramp 0.000 at 10.330']);
    expect(of('oscillator').map((node) => node.asked.at(-1))).toEqual(['stop at 10.330', 'stop at 10.330', 'stop at 10.330']);
    context.currentTime = 10.7;
    playing.stop();
    expect(whole?.asked).toHaveLength(2);
  });

  it('takes a sound apart when its last note has ended, and not before', () => {
    const { context, of } = fakeContext();
    const output = createOutput(context);
    playScore(output, SCORES.double, 10);
    const [first, second] = of('oscillator');
    const whole = of('gain')[1];
    first?.onended?.();
    expect([first, second, whole].map((node) => node?.into.length)).toEqual([0, 1, 1]);
    second?.onended?.();
    expect([first, second, whole].map((node) => node?.into.length)).toEqual([0, 0, 0]);
    expect((output.gain as unknown as FakeNode).path()).toEqual(['speakers']);
  });
});
