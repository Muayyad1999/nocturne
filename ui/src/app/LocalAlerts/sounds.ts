/**
 * The sounds a screen makes, as scores of tones (`docs/dev/spec-local-alerts.md`,
 * "Sounds"). There is no audio file to ship, license or load: `synth.ts`
 * plays these through the Web Audio API.
 *
 * Every note starts and ends on a ramp — 8 ms up, 30 ms down — so nothing
 * clicks; no note is louder than half of full scale; no two notes of a sound
 * overlap, so the loudest point of a sound is its loudest note; and no sound
 * lasts longer than 2.5 s.
 */

import type { ScreenSound } from '@/api/types/monitor';

/**
 * Sine and triangle only. The band-limited square and sawtooth an oscillator
 * makes overshoot their nominal peak (the Gibbs ripple), so a level that
 * looks like half scale would not be.
 */
export type Wave = 'sine' | 'triangle';

export interface Note {
  /** Seconds from the start of the sound. */
  start: number;
  /** Seconds, ramps included. */
  length: number;
  /** Hertz. */
  frequency: number;
  wave: Wave;
  /** The note's peak, as a share of full scale. */
  level: number;
  /** Fades from its peak over its length, as a struck bell does, instead of holding it. */
  decay?: boolean;
}

export const RAMP_UP_S = 0.008;
export const RAMP_DOWN_S = 0.03;
/** How fast a decaying note fades: to about a third of its peak in this many seconds. */
export const DECAY_S = 0.2;
export const MAX_LEVEL = 0.5;
export const MAX_LENGTH_S = 2.5;

/** C6 and E6, the two notes of the chime. */
const C6 = 1046.5;
const E6 = 1318.51;

const BEEP_LEVEL = 0.45;
const CHIME_LEVEL = 0.4;

function repeat(times: number, note: (index: number) => Note[]): Note[] {
  return Array.from({ length: times }, (_, index) => note(index)).flat();
}

/** Two tones, 960 Hz and 770 Hz, a quarter second each, four times: 2 s. */
const SIREN: readonly Note[] = repeat(4, (index) => [
  { start: index * 0.5, length: 0.25, frequency: 960, wave: 'triangle', level: BEEP_LEVEL },
  { start: index * 0.5 + 0.25, length: 0.25, frequency: 770, wave: 'triangle', level: BEEP_LEVEL },
]);

/** Three beeps at 880 Hz, 150 ms on and 100 ms off. */
const ALARM: readonly Note[] = repeat(3, (index) => [
  { start: index * 0.25, length: 0.15, frequency: 880, wave: 'triangle', level: BEEP_LEVEL },
]);

/** Two beeps at 660 Hz, 120 ms with 80 ms between. */
const DOUBLE: readonly Note[] = repeat(2, (index) => [
  { start: index * 0.2, length: 0.12, frequency: 660, wave: 'triangle', level: BEEP_LEVEL },
]);

function chime(first: number, second: number): readonly Note[] {
  return [
    { start: 0, length: 0.6, frequency: first, wave: 'sine', level: CHIME_LEVEL, decay: true },
    { start: 0.6, length: 0.85, frequency: second, wave: 'sine', level: CHIME_LEVEL, decay: true },
  ];
}

export const SCORES: Readonly<Record<Exclude<ScreenSound, 'none'>, readonly Note[]>> = {
  siren: SIREN,
  alarm: ALARM,
  double: DOUBLE,
  /** C6 then E6, soft decay, under 1.5 s. */
  chime: chime(C6, E6),
};

/** The chime played backwards, E6 then C6: what "it is over" sounds like. */
export const RESOLVED_CHIME: readonly Note[] = chime(E6, C6);

/**
 * The notes of a sound. The chime of a resolved notice falls where a firing
 * one rises; every other sound is the same for both. `none` is no notes, and
 * so is a sound an engine newer than this page may name.
 */
export function scoreFor(sound: ScreenSound, stage: 'firing' | 'resolved' = 'firing'): readonly Note[] {
  if (sound === 'chime' && stage === 'resolved') return RESOLVED_CHIME;
  return (SCORES as Partial<Record<ScreenSound, readonly Note[]>>)[sound] ?? [];
}

/** When the last note of a score ends, in seconds. */
export function scoreLength(notes: readonly Note[]): number {
  return notes.reduce((end, note) => Math.max(end, note.start + note.length), 0);
}

/** One automation step of a note's gain, in seconds from the note's start. */
export type Step =
  | { kind: 'set'; at: number; value: number }
  | { kind: 'linear'; at: number; value: number }
  /** Falls exponentially toward `value`, about two thirds of the way each `timeConstant`. */
  | { kind: 'target'; at: number; value: number; timeConstant: number };

/**
 * A note's loudness over time: silent at its start, up to its level in 8 ms,
 * held (or fading, for a decaying note) until 30 ms before its end, and down
 * to silence at its end. The fade is a target curve, which some engines
 * cannot hold mid-way, so the value it has reached when the last ramp starts
 * is worked out here and set there: the ramp starts from where the fade is.
 */
export function envelope(note: Note): Step[] {
  const holdUntil = note.length - RAMP_DOWN_S;
  const reached = note.decay ? note.level * Math.exp(-(holdUntil - RAMP_UP_S) / DECAY_S) : note.level;
  return [
    { kind: 'set', at: 0, value: 0 },
    { kind: 'linear', at: RAMP_UP_S, value: note.level },
    ...(note.decay ? [{ kind: 'target', at: RAMP_UP_S, value: 0, timeConstant: DECAY_S } as const] : []),
    { kind: 'set', at: holdUntil, value: reached },
    { kind: 'linear', at: note.length, value: 0 },
  ];
}
