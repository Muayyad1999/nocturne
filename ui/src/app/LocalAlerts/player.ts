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
import { LEAD_S, playBuffer, playScore, setVolume, type Output, type Playing } from './synth';
import type { ThisScreenPrefs } from './types';

/**
 * How long a person's own sound may take to come out of this browser's
 * database before the channel's sound plays instead. A database that never
 * answers must not turn a siren into silence.
 */
export const OWN_SOUND_WAIT_MS = 1_000;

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
    const mine: Sound = { alerts: alerts && new Set(alerts), rank, playing: null, stopped: false };
    sound = mine;
    const channelSound = () => {
      mine.playing = playScore(output, scoreFor(item.sound, item.stage), at());
    };
    if (!item.own) {
      channelSound();
      return;
    }
    let settled = false;
    const settle = (buffer: AudioBuffer | null) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (mine.stopped) return;
      if (buffer) mine.playing = playBuffer(output, buffer, at());
      else channelSound();
    };
    const timer = setTimeout(() => settle(null), OWN_SOUND_WAIT_MS);
    apis.ownSound(context).then(settle, () => settle(null));
  };

  return {
    play({ sound: item, soundFor, line, lineFor }, prefs) {
      const output = apis.gate.output(prefs.volume);
      if (!output) return;
      setVolume(output, prefs.volume);
      if (item) start(output, item, soundFor);
      if (!line) return;
      const said = apis.speaker.say(line, { voice: prefs.voice, volume: prefs.volume });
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
