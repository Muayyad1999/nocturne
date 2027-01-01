/**
 * Plays a score from `sounds.ts`, or a person's own sound, through one gain
 * node set from this screen's volume. It takes the audio context it plays on,
 * so the same code renders into a running context, into an
 * `OfflineAudioContext` and into a test's fake.
 */

import { envelope, RAMP_DOWN_S, type Note } from './sounds';

export interface Output {
  readonly context: BaseAudioContext;
  /** Every sound goes through this node; its gain is this screen's volume. */
  readonly gain: GainNode;
}

/** A sound that was started. */
export interface Playing {
  /** When it ends by itself, in the context's time. */
  readonly end: number;
  /** Ends it now, on the ramp every note ends on, so that it does not click. */
  stop(): void;
}

/**
 * Notes are scheduled this far ahead of the context's clock, so the first
 * ramp of a sound is never cut by the time it takes to set the notes up.
 */
export const LEAD_S = 0.03;

/**
 * The gain for a volume in percent: its square, because loudness is heard
 * roughly logarithmically and the square makes the slider's steps sound even.
 * 70 % is a gain of 0.49.
 */
export function volumeGain(percent: number): number {
  const share = Math.min(100, Math.max(0, Number.isFinite(percent) ? percent : 0)) / 100;
  return share * share;
}

/** The one gain node a context's sounds go through. */
export function createOutput(context: BaseAudioContext): Output {
  const gain = context.createGain();
  gain.connect(context.destination);
  return { context, gain };
}

/** Sets the volume, in percent, of every sound: also of one that is playing. */
export function setVolume(output: Output, volume: number): void {
  output.gain.gain.value = volumeGain(volume);
}

/**
 * The nodes of one sound behind a gain node of their own, so that all of it
 * can be ended at once: an alert that is acknowledged stops there and then,
 * in the middle of its siren.
 */
function startSound(output: Output, end: number, connect: (into: GainNode) => AudioScheduledSourceNode[]): Playing {
  const { context } = output;
  const whole = context.createGain();
  whole.connect(output.gain);
  const sources = connect(whole);
  let left = sources.length;
  for (const source of sources) {
    source.onended = () => {
      source.disconnect();
      left -= 1;
      if (left === 0) whole.disconnect();
    };
  }
  return {
    end,
    stop() {
      const now = context.currentTime;
      if (now >= end) return;
      whole.gain.setValueAtTime(1, now);
      whole.gain.linearRampToValueAtTime(0, now + RAMP_DOWN_S);
      for (const source of sources) source.stop(now + RAMP_DOWN_S);
    },
  };
}

/**
 * Schedules every note of `notes` from `at` (the context's time; by default a
 * moment from now). Each note's frequency is set with `frequency.value`
 * before its `start`.
 */
export function playScore(output: Output, notes: readonly Note[], at?: number): Playing {
  const { context } = output;
  const origin = at ?? context.currentTime + LEAD_S;
  const end = notes.reduce((last, note) => Math.max(last, origin + note.start + note.length), origin);
  return startSound(output, end, (into) =>
    notes.map((note) => {
      const start = origin + note.start;
      const oscillator = context.createOscillator();
      oscillator.type = note.wave;
      oscillator.frequency.value = note.frequency;
      const level = context.createGain();
      level.gain.value = 0;
      for (const step of envelope(note)) {
        const time = start + step.at;
        if (step.kind === 'set') level.gain.setValueAtTime(step.value, time);
        else if (step.kind === 'linear') level.gain.linearRampToValueAtTime(step.value, time);
        else level.gain.setTargetAtTime(step.value, time, step.timeConstant);
      }
      oscillator.connect(level);
      level.connect(into);
      oscillator.start(start);
      oscillator.stop(start + note.length);
      return oscillator;
    }),
  );
}

/** Plays decoded audio — a person's own sound — through the same gain node. */
export function playBuffer(output: Output, buffer: AudioBuffer, at?: number): Playing {
  const { context } = output;
  const start = at ?? context.currentTime + LEAD_S;
  return startSound(output, start + buffer.duration, (into) => {
    const source = context.createBufferSource();
    source.buffer = buffer;
    source.connect(into);
    source.start(start);
    return [source];
  });
}
