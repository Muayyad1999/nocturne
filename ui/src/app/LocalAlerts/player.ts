/**
 * What this room hears: one sound and one line at a time
 * (`docs/dev/spec-local-alerts.md`, "Repeats, bursts and the cap").
 *
 * It stops at once — in the middle of a siren, or of a line — when every
 * alert it is for has been acknowledged, resolved, snoozed or silenced here,
 * and when this screen is muted: whoever has just answered an alert should
 * not have to listen to the rest of it, and a person's own sound can last
 * fifteen seconds.
 */

import { soundRank, type Composed } from './burst';
import type { Gate } from './gate';
import { scoreFor } from './sounds';
import type { Said, Speaker } from './speech';
import { LEAD_S, playBuffer, playScore, type Output, type Playing } from './synth';
import type { ThisScreenPrefs } from './types';

/**
 * How long a person's own sound may take to come out of this browser's
 * database before the channel's sound plays instead. A database that never
 * answers must not turn a siren into silence.
 */
export const OWN_SOUND_WAIT_MS = 1_000;

/**
 * A line waits until its sound has ended, or nobody would understand its first
 * words — but no longer than this: a person's own sound can last fifteen
 * seconds. Nocturne's own are shorter than this, all of them.
 */
export const LINE_WAIT_MS = 3_000;

/** With less than this left of a sound, the next one waits for its end instead of cutting it. */
const TAIL_S = 0.25;

export interface PlayerApis {
  gate: Pick<Gate, 'output'>;
  speaker: Speaker;
  /** This screen's own sound, or null when there is none that plays. */
  ownSound: (context: BaseAudioContext) => Promise<AudioBuffer | null>;
}

export interface Player {
  /** Plays a burst's sound and says its line. */
  play(burst: Composed, prefs: Pick<ThisScreenPrefs, 'volume' | 'voice'>): void;
  /** An alert needs no more sound here: what plays or is said only for it, and for others like it, stops. */
  answered(alertId: string): void;
  /** Stops the sound and the line. */
  hush(): void;
  /** Stops the line only: this screen's speech was turned off. */
  hushSpeech(): void;
}

interface Sound {
  /** The alerts it is for that nobody has answered yet; null when it is for none (`Composed.soundFor`). */
  alerts: Set<string> | null;
  rank: number;
  /** Null while a person's own sound is still being read. */
  playing: Playing | null;
  stopped: boolean;
  /** When a line may be said. */
  quiet: Quiet;
}

/** The moment after which a line no longer waits for a sound. */
interface Quiet {
  come: Promise<void>;
  /** It comes in this time at the latest; the earliest of several counts. */
  within(ms: number): void;
  now(): void;
}

function quietToCome(): Quiet {
  const timers: ReturnType<typeof setTimeout>[] = [];
  let resolve: () => void = () => {};
  const come = new Promise<void>((done) => (resolve = done));
  const now = () => {
    for (const timer of timers) clearTimeout(timer);
    resolve();
  };
  return { come, within: (ms) => void timers.push(setTimeout(now, ms)), now };
}

interface Line {
  alerts: Set<string> | null;
  said: Said;
}

export function createPlayer(apis: PlayerApis): Player {
  let sound: Sound | null = null;
  /** The line being said and the one waiting behind it. */
  let lines: Line[] = [];

  const stopSound = () => {
    if (!sound) return;
    sound.stopped = true;
    sound.playing?.stop();
    sound.quiet.now();
    sound = null;
  };

  const hushSpeech = () => {
    lines = [];
    apis.speaker.stop();
  };

  const start = (output: Output, item: NonNullable<Composed['sound']>, alerts: Composed['soundFor']): void => {
    const rank = soundRank(item);
    const { context } = output;
    /** When the sound before this one ends; while it is still being read from this browser's database, no time soon. */
    let before = sound?.playing?.end ?? (sound ? Infinity : 0);
    if (sound && before - context.currentTime > TAIL_S) {
      // Only a person's own sound is long enough to be playing still when the
      // next burst is due. Two at once are a noise, and louder than either:
      // what is worse goes on and stands for both, as inside one burst;
      // otherwise the newer one takes over.
      if (sound.rank < rank) {
        for (const id of alerts ?? []) sound.alerts?.add(id);
        return;
      }
      stopSound();
      before = 0;
    }
    const at = () => (before > context.currentTime + LEAD_S ? before : undefined);
    const mine: Sound = { alerts: alerts && new Set(alerts), rank, playing: null, stopped: false, quiet: quietToCome() };
    mine.quiet.within(LINE_WAIT_MS);
    sound = mine;
    const begin = (playing: Playing) => {
      mine.playing = playing;
      mine.quiet.within((playing.end - context.currentTime) * 1_000);
    };
    const channelSound = () => begin(playScore(output, scoreFor(item.sound, item.stage), at()));
    if (!item.own) {
      channelSound();
      return;
    }
    const tooLate = new Promise<null>((resolve) => setTimeout(() => resolve(null), OWN_SOUND_WAIT_MS));
    void Promise.race([apis.ownSound(context).catch(() => null), tooLate]).then((buffer) => {
      if (mine.stopped) return;
      if (buffer) begin(playBuffer(output, buffer, at()));
      else channelSound();
    });
  };

  return {
    play({ sound: item, soundFor, line, lineFor }, prefs) {
      const output = apis.gate.output(prefs.volume);
      if (!output) return;
      if (item) start(output, item, soundFor);
      if (!line) return;
      // After the sound that plays now, which is not always this burst's.
      const said = apis.speaker.say(line, { voice: prefs.voice, volume: prefs.volume, after: sound?.quiet.come });
      lines = [...lines.filter((earlier) => earlier.said.pending()), { alerts: lineFor && new Set(lineFor), said }];
    },
    answered(alertId) {
      if (sound?.alerts?.delete(alertId) && sound.alerts.size === 0) stopSound();
      for (const { alerts, said } of lines) if (alerts?.delete(alertId) && alerts.size === 0) said.takeBack();
    },
    hush() {
      stopSound();
      hushSpeech();
    },
    hushSpeech,
  };
}
