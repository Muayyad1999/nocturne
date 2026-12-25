/**
 * Plays a score from `sounds.ts`, or a person's own sound, through one gain
 * node set from this screen's volume. It takes the audio context it plays on,
 * so the same code renders into a running context, into an
 * `OfflineAudioContext` and into a test's fake.
 */

import { envelope, type Note } from './sounds';

export interface Output {
  readonly context: BaseAudioContext;
  /** Every sound goes through this node; its gain is this screen's volume. */
  readonly gain: GainNode;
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

/** The one gain node a context's sounds go through, at `volume` percent. */
export function createOutput(context: BaseAudioContext, volume: number): Output {
  const gain = context.createGain();
  gain.gain.value = volumeGain(volume);
  gain.connect(context.destination);
  return { context, gain };
}

export function setVolume(output: Output, volume: number): void {
  output.gain.gain.value = volumeGain(volume);
}

/**
 * Schedules every note of `notes` from `at` (the context's time; by default a
 * moment from now) and answers when the sound ends. Each note's frequency is
 * set with `frequency.value` before its `start`.
 */
export function playScore(output: Output, notes: readonly Note[], at?: number): number {
  const { context } = output;
  const origin = at ?? context.currentTime + LEAD_S;
  let end = origin;
  for (const note of notes) {
    const start = origin + note.start;
    const stop = start + note.length;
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
    level.connect(output.gain);
    oscillator.onended = () => {
      oscillator.disconnect();
      level.disconnect();
    };
    oscillator.start(start);
    oscillator.stop(stop);
    end = Math.max(end, stop);
  }
  return end;
}

/** Plays decoded audio — a person's own sound — through the same gain node. */
export function playBuffer(output: Output, buffer: AudioBuffer, at?: number): number {
  const { context } = output;
  const start = at ?? context.currentTime + LEAD_S;
  const source = context.createBufferSource();
  source.buffer = buffer;
  source.connect(output.gain);
  source.onended = () => source.disconnect();
  source.start(start);
  return start + buffer.duration;
}
