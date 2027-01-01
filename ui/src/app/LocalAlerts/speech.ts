/**
 * The two kinds of text that leave Nocturne's window: a line said into the
 * room, and a system notification the operating system keeps in its history
 * and may show on a locked screen (`docs/dev/spec-local-alerts.md`, "Speech,
 * and the words that leave the window").
 *
 * Both are built here, from the alert's severity and its rule's name — a
 * person's words or Nocturne's — and from the device's name and the alert's
 * title only where the channel includes them: a device's name is what the
 * device calls itself, and a title can hold an interface's name or a line a
 * device logged. The detail, the instance, the value and an acknowledgement
 * note are never read. The desktop shell builds the same words in Rust, and
 * both are tested against the strings of the specification's table.
 */

import type { Alert, ScreenSettings, Severity } from '@/api/types/monitor';
import { severityWord } from './severity';

/** What the words are built from. */
export type AlertWords = Pick<Alert, 'severity' | 'rule_name' | 'device' | 'title'>;

/** What a channel lets leave the window. */
export type WordChoice = Pick<ScreenSettings, 'include_device' | 'include_title'>;

/** Which notice a spoken line is for. */
export type Stage = 'firing' | 'resolved';

/** Text taken from an alert is cut here. */
export const TEXT_LIMIT = 160;

/**
 * Redaction placeholders, as `nocturne-ai::redact` writes them and as it
 * recognises them already masked. Read out, `<secret:3>` is noise; a person
 * hearing "hidden value" knows something was there.
 */
const PLACEHOLDER = /<secret:\d+(?::weak)?>|<(?:hidden|removed|redacted)>/gi;

/**
 * Letters, digits, spaces and plain punctuation stay; everything else — the
 * markup some notification servers read in a body (`<b>`, `&amp;`), control
 * and direction-changing characters, emoji, backslashes — becomes a space.
 * A mark that belongs to its letter (`\p{M}`: a Thai or Hindi vowel sign, a
 * Hebrew point) is part of the letter: taken out, a rule named in one of
 * those scripts would be read with holes in its words.
 */
const NOT_PLAIN = /[^\p{L}\p{M}\p{Nd} .,:;!?'"()\-/%+#@_]/gu;

/**
 * Text from an alert as it may be said or shown outside the window: redaction
 * placeholders read "hidden value", anything but letters, digits, spaces and
 * plain punctuation is a space, runs of spaces are one, and it is cut at
 * {@link TEXT_LIMIT} characters.
 */
export function cleanText(text: string): string {
  const plain = text
    .replace(PLACEHOLDER, ' hidden value ')
    .normalize('NFC')
    .replace(NOT_PLAIN, ' ')
    .replace(/ {2,}/g, ' ')
    .trim();
  // By code point, so a letter outside the basic plane is never cut in half.
  return Array.from(plain).slice(0, TEXT_LIMIT).join('').trimEnd();
}

/** A sentence ends once: "Device down." but "Is it down?" stays. */
function sentence(text: string): string {
  return /[.!?]$/.test(text) ? text : `${text}.`;
}

function subjectOf(alert: AlertWords, words: WordChoice): string {
  return cleanText(words.include_title ? alert.title : alert.rule_name);
}

function placeOf(alert: AlertWords, words: WordChoice): string {
  const device = words.include_device && alert.device ? cleanText(alert.device) : '';
  return device ? ` on ${device}` : '';
}

/**
 * The line said for a notice: "Critical alert: Device down." — with the
 * device, "Critical alert on CORE-SW1: Device down."; for the resolved notice,
 * "Resolved: Device down." / "Resolved on CORE-SW1: Device down.".
 */
export function spokenLine(alert: AlertWords, words: WordChoice, stage: Stage): string {
  const lead = stage === 'resolved' ? 'Resolved' : `${severityWord(alert.severity)} alert`;
  const place = placeOf(alert, words);
  const subject = subjectOf(alert, words);
  return subject ? `${lead}${place}: ${sentence(subject)}` : `${lead}${place}.`;
}

/**
 * A system notification for a firing notice: "Critical alert" / "Device
 * down" — with the device, "Critical alert on CORE-SW1" / "Device down". A
 * resolved notice shows none.
 */
export function notificationWords(alert: AlertWords, words: WordChoice): { title: string; body: string } {
  return {
    title: `${severityWord(alert.severity)} alert${placeOf(alert, words)}`,
    body: subjectOf(alert, words),
  };
}

const alerts = (count: number, which = '') => `${count} ${which}${count === 1 ? 'alert' : 'alerts'}`;

/**
 * More than three notices due at once are one line, counted: "5 new alerts, 2
 * critical." — and, when some of them are resolved ones, "5 new alerts, 2
 * critical. 4 alerts resolved."
 */
export function burstLine(firing: readonly Severity[], resolved = 0): string {
  const critical = firing.filter((severity) => severity === 'critical').length;
  const parts: string[] = [];
  if (firing.length > 0) parts.push(`${alerts(firing.length, 'new ')}${critical > 0 ? `, ${critical} critical` : ''}.`);
  if (resolved > 0) parts.push(`${alerts(resolved)} resolved.`);
  return parts.join(' ');
}

function channelName(name: string): string {
  const clean = cleanText(name);
  return clean ? `the screen channel ${clean}` : 'a screen channel';
}

/** What a screen says when a screen channel is tested. */
export function testSpokenLine(name: string): string {
  return `This is a test of ${channelName(name)}. No device is in trouble.`;
}

/** The system notification of a screen channel's test. */
export function testNotificationWords(name: string): { title: string; body: string } {
  return {
    title: 'Nocturne test notification',
    body: `A test of ${channelName(name)}. No device is in trouble.`,
  };
}

// ------------------------------------------------------------------ voices

/** The part of a voice the choice reads. */
export type VoiceInfo = Pick<SpeechSynthesisVoice, 'voiceURI' | 'lang' | 'localService'>;

/**
 * A voice whose `localService` is false sends the text to an online service
 * (in Chrome, the voices named "Google …"). Such a voice is never chosen,
 * listed or used.
 */
export function isLocalVoice(voice: VoiceInfo): boolean {
  return voice.localService === true;
}

/**
 * The voice to speak with: this screen's choice when it is a local voice that
 * is still there, else the first local English one (the interface is in
 * English), else the first local one. `null` when there is no local voice:
 * speech is then unavailable on this screen. An utterance is never left to
 * the platform's default voice, which can be an online one.
 */
export function chooseVoice<V extends VoiceInfo>(voices: readonly V[], preferred: string | null): V | null {
  const local = voices.filter(isLocalVoice);
  const chosen = preferred === null ? undefined : local.find((voice) => voice.voiceURI === preferred);
  return chosen ?? local.find((voice) => /^en(?:[-_]|$)/i.test(voice.lang)) ?? local[0] ?? null;
}

// ----------------------------------------------------------------- speaking

export interface SpeechApis {
  synthesis: Pick<SpeechSynthesis, 'speak' | 'cancel' | 'getVoices'> | undefined;
  Utterance: (new (text: string) => SpeechSynthesisUtterance) | undefined;
}

/** The browser's own speech, where it has one. */
export function browserSpeech(): SpeechApis {
  const scope = globalThis as { speechSynthesis?: SpeechSynthesis; SpeechSynthesisUtterance?: typeof SpeechSynthesisUtterance };
  return { synthesis: scope.speechSynthesis, Utterance: scope.SpeechSynthesisUtterance };
}

export interface SpeakOptions {
  /** `voiceURI` of this screen's chosen voice, or null for the first local English one. */
  voice: string | null;
  /** 0–100, this screen's volume. */
  volume: number;
  /** What the line waits for before it is said: the sound it came with. */
  after?: Promise<void>;
}

/** A line handed to the speaker. */
export interface Said {
  /** Whether it is being said, or still waits to be. */
  pending(): boolean;
  /** Takes it back: cut short while it is being said, and not said if it still waits. */
  takeBack(): void;
}

export interface Speaker {
  /**
   * Says `text`, or keeps it as the one line waiting; a newer line replaces a
   * waiting one. A line whose turn it is, and which only waits for its sound,
   * is not replaced: while alerts keep coming, each would be replaced by the
   * next, and nothing would ever be said. Without a local voice nothing is said.
   */
  say(text: string, options: SpeakOptions): Said;
  /** Stops speaking and forgets what waits. */
  stop(): void;
}

/**
 * Some engines never report the end of an utterance; a line is taken as said
 * after this long a time per character, so speech cannot stall for good.
 */
const MS_PER_CHARACTER = 120;
const MIN_LINE_MS = 4_000;

interface Line {
  text: string;
  options: SpeakOptions;
}

/**
 * One line at a time: at most one waits, and a newer one replaces it. A line
 * the platform refuses (`not-allowed`) is given up, and only the line: a
 * browser may want a click of its own for speech while sounds play. Nothing
 * said is logged.
 */
export function createSpeaker(apis: SpeechApis): Speaker {
  const { synthesis, Utterance } = apis;
  /**
   * The line whose turn it is; without an utterance while it waits for its
   * sound. The utterance is kept here too: Chromium forgets one nothing refers
   * to, and then never says that it ended.
   */
  let current: { line: Line; utterance: SpeechSynthesisUtterance | null } | null = null;
  let waiting: Line | null = null;
  let watchdog: ReturnType<typeof setTimeout> | undefined;

  // Chromium loads its voices once they have been asked for, and answers none
  // until then: asked here, so the first alert does not find an empty list.
  synthesis?.getVoices();

  const next = () => {
    clearTimeout(watchdog);
    current = null;
    const line = waiting;
    waiting = null;
    if (line) start(line);
  };

  /** Gives a line its turn: it is said now, or once its sound is over. */
  function start(line: Line): void {
    if (!line.options.after) {
      speak(line);
      return;
    }
    current = { line, utterance: null };
    void line.options.after.then(() => {
      // Not when it was taken back meanwhile.
      if (current?.line === line) speak(line);
    });
  }

  function speak(line: Line): void {
    const voice = synthesis && chooseVoice(synthesis.getVoices(), line.options.voice);
    if (!synthesis || !Utterance || !voice) {
      next();
      return;
    }
    const utterance = new Utterance(line.text);
    utterance.voice = voice;
    utterance.lang = voice.lang;
    utterance.volume = Math.min(1, Math.max(0, line.options.volume / 100));
    const finish = () => {
      if (current?.utterance === utterance) next();
    };
    utterance.onend = finish;
    utterance.onerror = finish;
    current = { line, utterance };
    watchdog = setTimeout(
      () => {
        // Said by now, or stuck: an engine that is stuck would keep every
        // later line in its queue, so its queue is emptied first.
        synthesis.cancel();
        finish();
      },
      Math.max(MIN_LINE_MS, line.text.length * MS_PER_CHARACTER),
    );
    synthesis.speak(utterance);
  }

  return {
    say(text, options) {
      const line: Line = { text, options };
      if (current) waiting = line;
      else start(line);
      return {
        pending: () => waiting === line || current?.line === line,
        takeBack() {
          if (waiting === line) waiting = null;
          else if (current?.line === line) {
            if (current.utterance) synthesis?.cancel();
            next();
          }
        },
      };
    },
    stop() {
      waiting = null;
      if (!current) return;
      clearTimeout(watchdog);
      if (current.utterance) synthesis?.cancel();
      current = null;
    },
  };
}
