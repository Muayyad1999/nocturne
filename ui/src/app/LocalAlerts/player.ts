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

import { soundRank, type BurstItem, type Composed } from './burst';
import type { Gate } from './gate';
import { scoreFor } from './sounds';
import type { Speaker } from './speech';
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
  /**
   * Plays a burst's sound and says its line. `alerts` are the alerts it is
   * for, or null when it is for something nobody can answer (a test, a
   * resolved notice).
   */
  play(burst: Composed, alerts: ReadonlySet<string> | null, prefs: Pick<ThisScreenPrefs, 'volume' | 'voice'>): void;
  /** An alert needs no more sound here: what plays or is said only for it, and for others like it, stops. */
  answered(alertId: string): void;
  /** Stops the sound and the line. */
  hush(): void;
  /** Stops the line only: this screen's speech was turned off. */
  hushSpeech(): void;
}

interface Sound {
  alerts: Set<string> | null;
  rank: number;
  /** Null while a person's own sound is still being read. */
  playing: Playing | null;
  stopped: boolean;
}

interface Said {
  alerts: Set<string> | null;
  takeBack: () => void;
}

export function createPlayer(apis: PlayerApis): Player {
  let sound: Sound | null = null;
  /** The line being said and the one waiting behind it. */
  let said: Said[] = [];

  const stopSound = () => {
    if (!sound) return;
    sound.stopped = true;
    sound.playing?.stop();
    sound = null;
  };

  const hushSpeech = () => {
    said = [];
    apis.speaker.stop();
  };

  const start = (output: Output, item: BurstItem, alerts: ReadonlySet<string> | null): void => {
    const rank = soundRank(item);
    const { context } = output;
    let after = sound?.playing?.end ?? 0;
    if (sound && after - context.currentTime > TAIL_S) {
      // Only a person's own sound is long enough to be playing still when the
      // next burst is due. Two at once are a noise, and louder than either:
      // what is worse goes on and stands for both, as inside one burst;
      // otherwise the newer one takes over.
      if (sound.rank < rank) return;
      stopSound();
      after = 0;
    }
    const at = () => (after > context.currentTime + LEAD_S ? after : undefined);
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
    play({ sound: item, line }, alerts, prefs) {
      const output = apis.gate.output(prefs.volume);
      if (!output) return;
      setVolume(output, prefs.volume);
      if (item) start(output, item, alerts);
      if (!line) return;
      const takeBack = apis.speaker.say(line, { voice: prefs.voice, volume: prefs.volume });
      said = [...said.slice(-1), { alerts: alerts && new Set(alerts), takeBack }];
    },
    answered(alertId) {
      if (sound?.alerts?.delete(alertId) && sound.alerts.size === 0) stopSound();
      said = said.filter((line) => {
        if (!line.alerts?.delete(alertId) || line.alerts.size > 0) return true;
        line.takeBack();
        return false;
      });
    },
    hush() {
      stopSound();
      hushSpeech();
    },
    hushSpeech,
  };
}
