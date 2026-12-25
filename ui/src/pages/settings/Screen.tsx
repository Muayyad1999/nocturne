/**
 * Settings → This screen: how alerts sound, speak and show on this one screen
 * (`docs/dev/spec-local-alerts.md`, "Screens it touches").
 *
 * Nothing here is sent to the engine: the choices are this browser's, on this
 * computer — in the desktop application, this installation's. What every
 * screen hears is the channel's, and is set up in Monitoring → Rules.
 *
 * The desktop application listens to every screen channel and shows its
 * system notifications itself, so what only a browser has to choose — the
 * channels, the tab's mark, the browser's notifications, sound before a click
 * — is not on the page there.
 */

import { BellOff, ChevronDown, FileUp, Moon, Play, Trash, Volume2, VolumeOff, VolumeX } from 'lucide-react';
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { Link } from 'react-router';
import { useRpc } from '@/api/hooks';
import type { ChannelRow, ScreenSettings, ScreenSound, Severity, Weekday } from '@/api/types/monitor';
import {
  askForBrowserNotifications,
  canKeepOwnSound,
  MUTE_CHOICES,
  muteThisScreen,
  OWN_SOUND_MAX_BYTES,
  OWN_SOUND_MAX_MS,
  playSample,
  removeOwnSound,
  saveOwnSound,
  testNotificationWords,
  testSpokenLine,
  turnOnSound,
  unmuteThisScreen,
  useElectionMode,
  useGate,
  useIsDesktop,
  useLocalVoices,
  useNotificationAccess,
  useOwnSoundProblem,
  useSoundState,
  useThisScreen,
  type GateSnapshot,
  type SampleResult,
  type SoundState,
  type ThisScreenPrefs,
} from '@/app/LocalAlerts';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { confirm } from '@/design/Dialog';
import { DropdownMenu } from '@/design/DropdownMenu';
import { ErrorState } from '@/design/ErrorState';
import type { LucideIcon } from '@/design/Icon';
import { RadioGroup } from '@/design/RadioGroup';
import { SearchInput } from '@/design/SearchInput';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import { Slider } from '@/design/Slider';
import { StatusPill } from '@/design/StatusPill';
import { Switch } from '@/design/Switch';
import type { StatusTone } from '@/design/tone';
import { formatBytes, formatDuration, formatPercent, plural } from '@/lib/format';
import { storageKey } from '@/lib/storage';
import { formatTime } from '@/lib/time';
import { SEVERITIES, severityLabel } from '@/pages/monitoring/vocab';
import { Group, Setting } from './parts';
import styles from './Screen.module.css';
import shared from './Settings.module.css';

type ScreenChannel = ChannelRow & { screen: ScreenSettings };
type Choices = Omit<ThisScreenPrefs, 'v'>;

/** Changes some of this screen's choices, and says so beside the first of them. */
type Change = (patch: Partial<Choices>) => void;

/** What every part of the section is given. */
interface Part {
  prefs: ThisScreenPrefs;
  change: Change;
  /** The choice just kept, for the quiet "Saved" beside it. */
  saved: keyof Choices | null;
  desktop: boolean;
}

export function Screen() {
  const desktop = useIsDesktop();
  const [prefs, setPrefs] = useThisScreen();
  // The query Monitoring and the shell read, so all three always agree.
  const query = useRpc<ChannelRow[]>('notify.channels.list', undefined, { invalidateOn: ['monitor.status_changed'] });
  const channels = query.data && screenChannels(query.data);
  const state = useSoundState();
  const gate = useGate();
  const now = useSteadyWhilePressed<Moment>({ state, gate, prefs, channels });
  const [kept] = useState(browserKeepsChoices);
  const [saved, confirmSaved] = useQuietConfirmation();

  const change: Change = (patch) => {
    setPrefs(patch);
    if (kept) confirmSaved(Object.keys(patch)[0] as keyof Choices);
  };
  const part: Part = { prefs, change, saved, desktop };
  const ringing = channels && listened(channels, prefs, desktop).filter((channel) => channel.enabled);

  return (
    <div className={shared.stack}>
      <Kept desktop={desktop} kept={kept} />

      {query.isError && (
        <ErrorState
          size="compact"
          title={channels ? 'The screen channels could not be read again' : 'The screen channels could not be read'}
          error={query.error}
          onRetry={() => void query.refetch()}
        />
      )}
      {channels ? (
        <Now now={now} desktop={desktop} />
      ) : (
        query.isPending && <Skeleton height={54} shape="block" />
      )}

      {!desktop && <Listening {...part} channels={channels} />}
      <Sound {...part} gate={now.gate} />
      <Speech {...part} ringing={ringing} />
      {!desktop && <OutOfSight {...part} ringing={ringing} />}
      <OwnSound {...part} />
    </div>
  );
}

// ------------------------------------------------------------------ channels

/** The screen channels of the engine's answer, by name. */
function screenChannels(rows: readonly ChannelRow[]): ScreenChannel[] {
  return rows
    .filter((row): row is ScreenChannel => row.kind === 'screen' && Boolean(row.screen))
    .sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }));
}

/** Those this screen listens to: in the desktop every one, in a browser what was chosen. */
function listened(channels: readonly ScreenChannel[], { listen }: ThisScreenPrefs, desktop: boolean): ScreenChannel[] {
  return channels.filter(({ id }) => desktop || listen === 'all' || listen.includes(id));
}

/** Names in a sentence — "Night shift or Workshop" — or their number, when nobody would read them. */
function anyOf(channels: readonly ScreenChannel[]): string {
  if (channels.length > 3) return `any of ${plural(channels.length, 'channel')}`;
  return new Intl.ListFormat('en-GB', { type: 'disjunction' }).format(channels.map(({ name }) => name));
}

function RulesLink() {
  return <Link to="/monitoring/rules">Monitoring → Rules</Link>;
}

// ----------------------------------------------------------------- where kept

/** Whether this browser keeps anything for the page: with site data blocked it does not, nor in some private windows. */
function browserKeepsChoices(): boolean {
  const key = storageKey('screen.kept');
  try {
    localStorage.setItem(key, '1');
    localStorage.removeItem(key);
    return true;
  } catch {
    return false;
  }
}

function Kept({ desktop, kept }: { desktop: boolean; kept: boolean }) {
  const keeper = desktop ? 'installation' : 'browser';
  if (!kept) {
    return (
      <p className={shared.note} data-tone="warn">
        This {keeper} keeps nothing for this page{!desktop && ' (a private window may not)'}, so these choices last only
        until it is closed; they change nothing for anybody else.
      </p>
    );
  }
  return (
    <p className={styles.kept}>
      These choices are kept by this {keeper} on this computer and change nothing for anybody else.
    </p>
  );
}

/** How long "Saved" stays beside a choice: as long as in every other section. */
const CONFIRM_MS = 1_800;

function useQuietConfirmation(): [keyof Choices | null, (choice: keyof Choices) => void] {
  const [saved, setSaved] = useState<keyof Choices | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  return [
    saved,
    (choice) => {
      setSaved(choice);
      clearTimeout(timer.current);
      timer.current = setTimeout(() => setSaved(null), CONFIRM_MS);
    },
  ];
}

// ----------------------------------------------------------------- right now

/** What the card at the top is written from. */
interface Moment {
  state: SoundState;
  gate: GateSnapshot;
  prefs: ThisScreenPrefs;
  /** Undefined while the engine has not answered. */
  channels: readonly ScreenChannel[] | undefined;
}

/** How long after a release its click may still come: a finger's follows by a moment. */
const CLICK_GRACE_MS = 400;
/** A press whose end the page never hears of (the list of a `<select>` takes it) counts as over by then. */
const PRESS_MAX_MS = 2_000;

/**
 * `value`, held as it was while a press is on the page. The first press
 * anywhere turns sound on at its very start: the card would change, and with
 * a line of text less move everything under it, before the release — and the
 * click would miss what was pressed.
 */
function useSteadyWhilePressed<T>(value: T): T {
  const [held, setHeld] = useState<{ value: T } | null>(null);
  const latest = useRef(value);
  useEffect(() => {
    latest.current = value;
  });
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const letGoIn = (ms: number) => {
      clearTimeout(timer);
      timer = setTimeout(() => setHeld(null), ms);
    };
    const onPress = () => {
      setHeld({ value: latest.current });
      letGoIn(PRESS_MAX_MS);
    };
    const onRelease = () => letGoIn(CLICK_GRACE_MS);
    const onClick = () => letGoIn(0);
    // On the window, which hears a press before the document, where the sound gate listens.
    const options = { capture: true, passive: true };
    window.addEventListener('pointerdown', onPress, options);
    window.addEventListener('pointerup', onRelease, options);
    window.addEventListener('pointercancel', onRelease, options);
    window.addEventListener('click', onClick, options);
    return () => {
      clearTimeout(timer);
      window.removeEventListener('pointerdown', onPress, options);
      window.removeEventListener('pointerup', onRelease, options);
      window.removeEventListener('pointercancel', onRelease, options);
      window.removeEventListener('click', onClick, options);
    };
  }, []);
  return held ? held.value : value;
}

/** A time of day, as the status bar writes it: `14:30`. */
const hhmm = (at: number) => formatTime(at).slice(0, 5);

/** Until when this screen is muted, in words; null when it is not. */
function mutedUntil({ muted_until: until }: ThisScreenPrefs): string | null {
  if (until === 'manual') return 'until you unmute it';
  return until !== null && until > Date.now() ? `until ${hhmm(until)}` : null;
}

interface Line {
  tone: StatusTone;
  icon: LucideIcon;
  label: string;
  text: string;
}

/** What this screen's sound does now, and why: the status bar's words, with room for the reason. */
function lineOf({ state, gate, prefs, channels = [] }: Moment, desktop: boolean): Line {
  const mine = listened(channels, prefs, desktop);
  const ringing = mine.filter((channel) => channel.enabled);
  switch (state) {
    case 'on':
      return { tone: 'ok', icon: Volume2, label: 'Sound on', text: `An alert on ${anyOf(ringing)} makes its sound here.` };
    case 'waiting_for_click':
      return {
        tone: 'warn',
        icon: VolumeOff,
        label: 'Sound waits for a click',
        text: `${
          desktop
            ? 'This window can play sound only after you click or press a key in it.'
            : gate.reason === 'policy'
              ? 'This browser does not allow sound before a click here, although this screen asked for it.'
              : 'This browser lets a page play sound only after you click or press a key on it.'
        } Alerts are shown either way.`,
      };
    case 'muted':
      return {
        tone: 'idle',
        icon: VolumeX,
        label: typeof prefs.muted_until === 'number' ? `Muted until ${hhmm(prefs.muted_until)}` : 'Muted',
        text: 'No sound and no spoken line on this screen. Alerts are still shown.',
      };
    case 'quiet_hours':
      return { tone: 'idle', icon: Moon, label: 'Quiet hours', text: `${quietNow(ringing)} Alerts are still shown.` };
    case 'off_here':
      return {
        tone: 'idle',
        icon: VolumeX,
        label: 'Sound off here',
        text: `${prefs.sound ? 'The volume below is 0' : 'Sound is switched off below'}, so nothing is played or spoken here. Alerts are still shown.`,
      };
    case 'unavailable':
      return {
        tone: 'warn',
        icon: VolumeOff,
        label: desktop ? 'No sound in this window' : 'No sound in this browser',
        text: `${desktop ? 'This computer’s web view cannot play sound.' : 'This browser cannot play sound from a page.'} Alerts are shown either way.`,
      };
    case 'no_channel':
      return { tone: 'warn', icon: BellOff, label: 'Nothing rings here', text: whyNothingRings(channels, mine, desktop) };
  }
}

/** Every channel here is in its quiet hours, so each ends its own at the time it was given. */
function quietNow(channels: readonly ScreenChannel[]): string {
  if (channels.length > 3) return `All ${plural(channels.length, 'channel')} this screen listens to are in their quiet hours.`;
  const each = channels.map(
    ({ name, screen: { quiet } }) => `${name} until ${quiet?.to}${quiet?.keep === 'critical' ? ' (critical alerts still sound)' : ''}`,
  );
  return `Quiet now: ${each.join(', ')}.`;
}

function whyNothingRings(channels: readonly ScreenChannel[], mine: readonly ScreenChannel[], desktop: boolean): string {
  const so = 'so no alert makes a sound or shows its strip here.';
  if (channels.length === 0) return `There is no screen channel, ${so} Add one, of the kind Screens, in Monitoring → Rules.`;
  if (!channels.some((channel) => channel.enabled)) return `Every screen channel is switched off in Monitoring → Rules, ${so}`;
  if (desktop) return `No screen channel is switched on, ${so}`;
  if (mine.length > 0) return `Every channel ticked below is switched off in Monitoring → Rules, ${so}`;
  return `No channel is ticked below, ${so}`;
}

/** The card at the top: what sound does here now, and what can be done about it at once. */
function Now({ now, desktop }: { now: Moment; desktop: boolean }) {
  const [turningOn, setTurningOn] = useState(false);
  const [refused, setRefused] = useState(false);
  const { tone, icon, label, text } = lineOf(now, desktop);
  const waiting = now.state === 'waiting_for_click';
  const muted = mutedUntil(now.prefs);
  if (refused && !waiting) setRefused(false);

  const turnOn = async () => {
    setTurningOn(true);
    setRefused(!(await turnOnSound()));
    setTurningOn(false);
  };

  return (
    <Place className={styles.now} data-tone={tone}>
      <div role="status" className={styles.nowText}>
        <StatusPill tone={tone} icon={icon}>
          {label}
        </StatusPill>
        <p>
          {refused ? NO_SOUND_STILL[desktop ? 'desktop' : 'browser'] : text}
          {muted && now.state !== 'muted' && ` This screen is also muted ${muted}.`}
        </p>
      </div>
      {/* Where nothing can sound, there is nothing to mute. */}
      {now.state !== 'unavailable' && (
        <div className={styles.nowActions}>
          {waiting && (
            <Button variant="primary" icon={Volume2} loading={turningOn} onClick={() => void turnOn()}>
              Turn on sound here
            </Button>
          )}
          {muted && (
            <Button icon={Volume2} onClick={unmuteThisScreen}>
              Unmute
            </Button>
          )}
          <DropdownMenu
            aria-label="Mute this screen"
            placement="bottom-end"
            items={MUTE_CHOICES.map((choice) => ({ label: choice.label, onSelect: () => muteThisScreen(choice.ms) }))}
            trigger={
              <Button icon={VolumeX} trailingIcon={ChevronDown}>
                Mute here
              </Button>
            }
          />
        </div>
      )}
    </Place>
  );
}

const NO_SOUND_STILL = {
  browser:
    'This browser still does not let the page play sound. Allow sound for this site in the browser’s own settings, then try again. Alerts are shown either way.',
  desktop: 'This window still cannot play sound. Check this computer’s sound output, then try again. Alerts are shown either way.',
};

/**
 * A place whose control can go away under the person's finger: "Unmute" has
 * nothing left to do once it was pressed. The browser would drop the focus on
 * the page, and the next Tab start at its top. The place takes it itself, and
 * a screen reader reads what it says now; not the control next to it, which a
 * key still held down would press.
 */
function Place({ children, ...rest }: { children: ReactNode; className?: string; 'data-tone'?: StatusTone }) {
  const place = useRef<HTMLDivElement>(null);
  const focused = useRef<Element | null>(null);
  useLayoutEffect(() => {
    if (!focused.current || focused.current.isConnected) return;
    focused.current = null;
    if (!document.activeElement || document.activeElement === document.body) place.current?.focus({ preventScroll: true });
  });
  return (
    <div
      {...rest}
      ref={place}
      tabIndex={-1}
      onFocus={(event) => {
        focused.current = event.target;
      }}
      onBlur={() => {
        focused.current = null;
      }}
    >
      {children}
    </div>
  );
}

// ------------------------------------------------------------- what it hears

/** Above this many channels a person looks one up by name rather than down the list. */
const MANY_CHANNELS = 10;

function Listening({ prefs, change, saved, channels }: Part & { channels: readonly ScreenChannel[] | undefined }) {
  const [find, setFind] = useState('');
  /** The ticks as they were before "Every screen channel" was chosen, for whoever changes their mind. */
  const ticksBefore = useRef<string[] | null>(null);
  const { listen } = prefs;
  const every = listen === 'all';
  const ticked = (id: string) => every || listen.includes(id);

  const choose = (choice: string) => {
    if (choice === 'every') {
      if (!every) ticksBefore.current = listen;
      change({ listen: 'all' });
    } else {
      // From every one to the same ones by name: what is heard changes with the first tick, not before.
      change({ listen: ticksBefore.current ?? (channels ?? []).map(({ id }) => id) });
    }
  };
  // Written from the channels there are, so the id of a deleted one goes with the next change.
  const tick = (id: string, on: boolean) =>
    change({ listen: (channels ?? []).map((channel) => channel.id).filter((other) => (other === id ? on : ticked(other))) });

  const many = (channels?.length ?? 0) > MANY_CHANNELS;
  const shown = (channels ?? []).filter(({ name }) => !many || name.toLowerCase().includes(find.trim().toLowerCase()));
  const deaf = channels?.some(({ enabled }) => enabled) && !channels.some(({ id, enabled }) => enabled && ticked(id));

  return (
    <Group
      title="What this screen listens to"
      description={
        <>
          Rules send alerts to screen channels, and a screen rings for the channels it listens to. The channels are set up
          in <RulesLink />.
        </>
      }
      actions={<Saved show={saved === 'listen'} />}
    >
      <div className={shared.stack}>
        <RadioGroup
          aria-label="What this screen listens to"
          value={every ? 'every' : 'some'}
          onChange={choose}
          options={[
            { value: 'every', label: 'Every screen channel', description: 'Also those added later.' },
            {
              value: 'some',
              label: 'Only those ticked here',
              description:
                'An alert on another channel makes no sound here and does not show on the strip. It is in Monitoring → Alerts all the same.',
              // Without the list there is nothing to tick.
              disabled: !channels && every,
            },
          ]}
        />
        {channels ? (
          <>
            {many && (
              <SearchInput aria-label="Find a channel" value={find} onChange={setFind} className={styles.find} />
            )}
            {channels.length > 0 && (
              <ul className={styles.channels} aria-label="Screen channels">
                {shown.map((channel) => (
                  <li key={channel.id}>
                    <Checkbox
                      className={styles.channel}
                      checked={ticked(channel.id)}
                      onChange={(event) => tick(channel.id, event.target.checked)}
                    >
                      <span className={styles.channelName}>{channel.name}</span>
                      <span className={styles.channelFacts}>{channelFacts(channel).join(' · ')}</span>
                    </Checkbox>
                  </li>
                ))}
                {shown.length === 0 && <li className={styles.noMatch}>No screen channel is called “{find.trim()}”.</li>}
              </ul>
            )}
            {deaf && (
              <p className={shared.note} data-tone="warn">
                Nothing rings on this screen: no channel that is switched on is ticked.
              </p>
            )}
          </>
        ) : (
          !every && (
            <p className={shared.muted}>
              {plural(listen.length, 'channel is', 'channels are')} ticked. They can be shown and changed once the screen
              channels have been read.
            </p>
          )
        )}
      </div>
    </Group>
  );
}

/** What a person choosing a channel wants to know of it, in the words Monitoring → Rules uses. */
function channelFacts({ enabled, min_severity: floor, screen }: ScreenChannel): string[] {
  const facts = [
    floor === 'critical' ? 'Critical only' : floor === 'info' ? 'Every severity' : `${severityLabel(floor)} and above`,
  ];
  if (screen.speak) facts.push('Speaks');
  if (screen.quiet) {
    const { from, to, days, keep } = screen.quiet;
    const on = days.length < 7 ? ` on ${days.map((day) => WEEKDAY[day]).join(', ')}` : '';
    facts.push(`Quiet ${from} to ${to}${on}${keep === 'critical' ? ', critical alerts excepted' : ''}`);
  }
  if (!enabled) facts.push('Switched off');
  return facts;
}

const WEEKDAY: Record<Weekday, string> = { mon: 'Mon', tue: 'Tue', wed: 'Wed', thu: 'Thu', fri: 'Fri', sat: 'Sat', sun: 'Sun' };

/** The quiet confirmation of `parts.tsx`, for a choice that is not one row. */
function Saved({ show }: { show: boolean }) {
  return (
    <span className={shared.saved} data-show={show || undefined} aria-live="polite">
      {show && 'Saved'}
    </span>
  );
}

// -------------------------------------------------------------------- sound

const SAMPLES: readonly { value: Exclude<ScreenSound, 'none'>; label: string }[] = [
  { value: 'siren', label: 'Siren' },
  { value: 'alarm', label: 'Alarm' },
  { value: 'double', label: 'Double beep' },
  { value: 'chime', label: 'Chime' },
];

function Sound({ prefs, change, saved, desktop, gate }: Part & { gate: GateSnapshot }) {
  const [sample, setSample] = useState<Exclude<ScreenSound, 'none'>>('siren');
  const [heard, play] = useSample(prefs, desktop);
  const tabs = useElectionMode();

  return (
    <Group title="Sound">
      <Setting
        narrow
        label="Sound"
        help="Off, this screen plays and says nothing. Alerts are still shown on it."
        saved={saved === 'sound'}
      >
        <Switch aria-label="Sound" checked={prefs.sound} onChange={(event) => change({ sound: event.target.checked })} />
      </Setting>

      <Setting
        label="Volume"
        help="For sounds and spoken lines on this screen, within this computer’s own volume. A sample plays here and nowhere else, muted or not."
        saved={saved === 'volume'}
      >
        <Slider
          aria-label="Volume"
          value={prefs.volume}
          step={5}
          formatValue={formatPercent}
          onChange={(volume) => change({ volume })}
        />
        <div className={shared.row}>
          <Select
            aria-label="Sample"
            className={styles.sample}
            options={SAMPLES}
            value={sample}
            onChange={(event) => setSample(event.target.value as typeof sample)}
          />
          <Button icon={Play} onClick={() => void play(sample)}>
            Play a sample here
          </Button>
        </div>
        <Result>{heard}</Result>
      </Setting>

      {!desktop && (
        <Setting
          narrow
          label="Play sound without waiting for a click"
          help={
            <>
              For a wall screen that has to sound after it reloads by itself. The browser decides: in Chrome and Edge the
              administrator’s policy <code>AutoplayAllowlist</code> has to list <code>{window.location.origin}</code>, in
              Firefox this site’s permission “Autoplay” has to allow audio. It takes effect the next time this page loads.
            </>
          }
          error={
            prefs.start_without_click &&
            gate.reason === 'policy' &&
            'This browser did not allow it when this page loaded: sound waits for a click. In Chrome and Edge the administrator’s policy AutoplayAllowlist allows it, in Firefox this site’s permission “Autoplay”.'
          }
          saved={saved === 'start_without_click'}
        >
          <Switch
            aria-label="Play sound without waiting for a click"
            checked={prefs.start_without_click}
            onChange={(event) => change({ start_without_click: event.target.checked })}
          />
        </Setting>
      )}

      {tabs === 'every_tab' && (
        <p className={shared.note}>
          This browser gives its tabs no way to agree on which one plays: every tab with Nocturne open makes the sound. Keep
          one open.
        </p>
      )}
    </Group>
  );
}

/** Plays a sample on this screen, and what became of it, in words that say what to do about it. */
function useSample(prefs: ThisScreenPrefs, desktop: boolean): [string | null, (sound: ScreenSound | 'own') => Promise<void>] {
  const [words, setWords] = useState<string | null>(null);
  return [
    words,
    async (sound) => {
      const { volume } = prefs;
      setWords(sampleWords(await playSample(sound), sound, volume, desktop));
    },
  ];
}

function sampleWords(result: SampleResult, sound: ScreenSound | 'own', volume: number, desktop: boolean): string {
  switch (result) {
    case 'played':
      return heardAt(volume, desktop, 'Played');
    case 'waiting_for_click':
      return desktop
        ? 'This window could not play it. Check this computer’s sound output, then try again.'
        : 'This browser did not let the page play it. Allow sound for this site in the browser’s own settings, then try again.';
    case 'unavailable':
      if (sound === 'own') return 'It could not be played here. Choose the file again.';
      return desktop ? 'This computer’s web view cannot play sound.' : 'This browser cannot play sound from a page.';
  }
}

/** The page cannot know whether anybody heard it; it can say where else to look. */
function heardAt(volume: number, desktop: boolean, done: 'Played' | 'Said'): string {
  if (volume === 0) return 'The volume is 0, so there was nothing to hear.';
  return `${done} at ${formatPercent(volume)}. Heard nothing? Check this computer’s own volume${desktop ? '' : ', and that this tab is not muted'}.`;
}

/** What a press did, announced to a screen reader too. */
function Result({ children }: { children: ReactNode }) {
  return (
    <p className={styles.result} aria-live="polite">
      {children}
    </p>
  );
}

// ------------------------------------------------------------------- speech

/** Browsers load their voices late and never say that there are none: an empty list is believed after this long. */
const VOICES_LATE_MS = 1_500;

/** `voiceURI` cannot be empty, so this stands for "no choice of one's own". */
const AUTOMATIC = '';

/**
 * The voice used while none is chosen: the first local English one, since
 * Nocturne's lines are English, else the first. The rule of `chooseVoice` in
 * `LocalAlerts/speech.ts`, which is not exported; `Screen.test.tsx` holds the
 * two together.
 */
export function automaticVoice<V extends { lang: string }>(voices: readonly V[]): V | undefined {
  return voices.find(({ lang }) => isEnglish(lang)) ?? voices[0];
}

const isEnglish = (lang: string) => /^en(?:[-_]|$)/i.test(lang);

function Speech({ prefs, change, saved, desktop, ringing }: Part & { ringing: readonly ScreenChannel[] | undefined }) {
  const voices = useLocalVoices();
  const [waited, setWaited] = useState(false);
  const [saying, setSaying] = useState(false);
  const [heard, setHeard] = useState<string | null>(null);
  useEffect(() => {
    const timer = setTimeout(() => setWaited(true), VOICES_LATE_MS);
    return () => clearTimeout(timer);
  }, []);

  const none = voices === null || (voices.length === 0 && waited);
  const chosen = voices?.find(({ voiceURI }) => voiceURI === prefs.voice);
  const gone = prefs.voice !== null && Boolean(voices?.length) && !chosen;
  const voice = chosen ?? automaticVoice(voices ?? []);
  const speaking = ringing?.filter((channel) => channel.screen.speak);

  const say = async () => {
    if (!voice) return;
    const { volume } = prefs;
    setSaying(true);
    const said = await sayHere(testSpokenLine(ringing?.[0]?.name ?? ''), voice, volume);
    setSaying(false);
    setHeard(said ? heardAt(volume, desktop, 'Said') : 'This voice did not speak. Choose another one.');
  };

  return (
    <Group title="Speech">
      <Setting
        narrow
        label="Say alerts aloud"
        help={
          !prefs.sound ? (
            'Sound is off on this screen, so nothing is said either.'
          ) : !speaking ? (
            'An alert is said once, when it arrives, if its channel speaks.'
          ) : speaking.length > 0 ? (
            `An alert on ${anyOf(speaking)} is said once, when it arrives.`
          ) : (
            <>
              None of the channels this screen listens to speaks. Turn on Speak for one in <RulesLink />.
            </>
          )
        }
        error={
          none &&
          (voices === null
            ? `${desktop ? 'This computer’s web view' : 'This browser'} cannot speak, so nothing is said on this screen.`
            : 'No voice on this computer speaks without sending the words to an online service, so nothing is said on this screen. Voices are added in this computer’s own speech settings.')
        }
        saved={saved === 'speech'}
      >
        <Switch
          aria-label="Say alerts aloud"
          checked={prefs.speech && !none}
          disabled={none}
          onChange={(event) => change({ speech: event.target.checked })}
        />
      </Setting>

      {!none && voices && (
        <Setting
          label="Voice"
          help="Only voices that speak on this computer: an online one would be sent the words."
          error={gone && 'The voice chosen here is no longer on this computer, so the automatic one speaks. Choose another.'}
          saved={saved === 'voice'}
        >
          <Select
            aria-label="Voice"
            value={prefs.voice ?? AUTOMATIC}
            disabled={voices.length === 0}
            onChange={(event) => change({ voice: event.target.value === AUTOMATIC ? null : event.target.value })}
          >
            {voices.length === 0 ? (
              <option value={prefs.voice ?? AUTOMATIC}>Looking for voices…</option>
            ) : (
              <VoiceOptions voices={voices} gone={gone ? prefs.voice : null} />
            )}
          </Select>
          <div>
            <Button icon={Play} loading={saying} disabled={!voice} onClick={() => void say()}>
              Hear it here
            </Button>
          </div>
          <Result>{heard}</Result>
        </Setting>
      )}
    </Group>
  );
}

function VoiceOptions({ voices, gone }: { voices: readonly SpeechSynthesisVoice[]; gone: string | null }) {
  const automatic = automaticVoice(voices);
  const groups = [
    { label: 'English', voices: voices.filter(({ lang }) => isEnglish(lang)) },
    { label: 'Other languages', voices: voices.filter(({ lang }) => !isEnglish(lang)) },
  ];
  return (
    <>
      <option value={AUTOMATIC}>Automatic{automatic && ` (${automatic.name})`}</option>
      {gone !== null && (
        <option value={gone} disabled>
          The voice chosen before
        </option>
      )}
      {groups.map(
        (group) =>
          group.voices.length > 0 && (
            <optgroup key={group.label} label={group.label}>
              {[...group.voices]
                .sort((a, b) => a.lang.localeCompare(b.lang) || a.name.localeCompare(b.name))
                .map((voice, index) => (
                  // Two voices of one computer can share a `voiceURI`.
                  <option key={`${index} ${voice.voiceURI}`} value={voice.voiceURI}>
                    {voice.name} ({voice.lang.replace('_', '-')})
                  </option>
                ))}
            </optgroup>
          ),
      )}
    </>
  );
}

/** The line being said. Chromium forgets an utterance nothing refers to, and then never says that it ended. */
let saidHere: SpeechSynthesisUtterance | null = null;

/**
 * Says a line on this computer with `voice` — always one of the local ones —
 * and answers, when it is over, whether it was said. An alert that arrives
 * meanwhile waits for its end to be said; its sound does not.
 */
function sayHere(text: string, voice: SpeechSynthesisVoice, volume: number): Promise<boolean> {
  return new Promise((resolve) => {
    const line = new SpeechSynthesisUtterance(text);
    line.voice = voice;
    line.lang = voice.lang;
    line.volume = volume / 100;
    const over = (said: boolean) => {
      clearTimeout(late);
      saidHere = null;
      resolve(said);
    };
    // Some engines never report the end of a line.
    const late = setTimeout(() => over(true), Math.max(4_000, text.length * 120));
    line.onend = () => over(true);
    // Cut short — this screen was muted, say — is not a voice that does not work.
    line.onerror = ({ error }) => over(error === 'canceled' || error === 'interrupted');
    saidHere = line;
    speechSynthesis.speak(saidHere);
  });
}

// ------------------------------------------------------------- out of sight

function OutOfSight({ prefs, change, saved, ringing }: Part & { ringing: readonly ScreenChannel[] | undefined }) {
  return (
    <Group title="When this page is out of sight">
      <Setting
        narrow
        label="Mark the tab"
        help="While alerts ring here and another tab is in front, this one’s title counts them and its icon changes."
        saved={saved === 'title_mark'}
      >
        <Switch
          aria-label="Mark the tab"
          checked={prefs.title_mark}
          onChange={(event) => change({ title_mark: event.target.checked })}
        />
      </Setting>
      <BrowserNotifications prefs={prefs} change={change} saved={saved} channel={ringing?.[0]?.name ?? ''} />
    </Group>
  );
}

/** Never on the page in the desktop application, whose `Notification` is a stand-in the page may not use. */
function BrowserNotifications({ prefs, change, saved, channel }: Pick<Part, 'prefs' | 'change' | 'saved'> & { channel: string }) {
  const access = useNotificationAccess();
  const [asking, setAsking] = useState(false);
  const [unanswered, setUnanswered] = useState(false);
  const [shown, setShown] = useState<string | null>(null);
  const label = 'Browser notifications';

  if (access === 'insecure') {
    return (
      <Setting label={label} help="None here: a browser shows them only for a page opened over HTTPS, and this one came over plain HTTP.">
        {null}
      </Setting>
    );
  }
  if (access === 'desktop' || access === 'unsupported') {
    return (
      <Setting label={label} help="None here: this browser has no notifications for pages.">
        {null}
      </Setting>
    );
  }

  const ask = async () => {
    setAsking(true);
    setUnanswered((await askForBrowserNotifications()) === 'default');
    setAsking(false);
  };
  const showOne = () => {
    const { title, body } = testNotificationWords(channel);
    try {
      new Notification(title, { body });
      setShown('One is on its way. If none appears, allow this browser’s notifications in this computer’s own settings.');
    } catch {
      // Chrome on Android lets only an installed application show them.
      setShown('This browser shows notifications only for installed applications, so this page cannot show any.');
    }
  };

  return (
    <Setting
      narrow={access === 'granted'}
      label={label}
      help={
        access === 'denied'
          ? 'This browser was told to show none for this site. That is changed in the site’s settings, beside the address; it is noticed here when you come back.'
          : 'The channel says when: while this window is not in front, unless it is set otherwise. The computer may keep them in its history and show them on its locked screen.'
      }
      saved={saved === 'browser_notifications'}
    >
      <Place className={styles.place}>
        {access === 'default' && (
          <Button loading={asking} onClick={() => void ask()}>
            Allow browser notifications…
          </Button>
        )}
        {access === 'granted' && (
          <>
            <Switch
              aria-label={label}
              checked={prefs.browser_notifications}
              onChange={(event) => change({ browser_notifications: event.target.checked })}
            />
            {prefs.browser_notifications && <Button onClick={showOne}>Show one here</Button>}
          </>
        )}
      </Place>
      <Result>{access === 'default' ? unanswered && 'The browser’s question was closed without an answer.' : shown}</Result>
    </Setting>
  );
}

// --------------------------------------------------------- a sound of one's own

/** What a sound of one's own replaces unless the person says otherwise. */
const OWN_SOUND_FOR: readonly Severity[] = ['critical', 'high'];

function OwnSound({ prefs, change, saved, desktop }: Part) {
  const [canKeep] = useState(canKeepOwnSound);
  const [reading, setReading] = useState(false);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [heard, play] = useSample(prefs, desktop);
  const { problem } = useOwnSoundProblem();
  const input = useRef<HTMLInputElement>(null);
  const own = prefs.own_sound;
  const keeper = desktop ? 'installation' : 'browser';

  const choose = async (file: File) => {
    setReading(true);
    setRefusal(null);
    try {
      await saveOwnSound(file, own?.severities ?? OWN_SOUND_FOR);
    } catch (error) {
      setRefusal(sentence(error));
    }
    setReading(false);
  };
  const remove = async (name: string) => {
    const sure = await confirm({
      title: `Remove “${name}”?`,
      description: `The channels’ own sounds play here again. The copy this ${keeper} keeps is deleted; the file it was chosen from is not touched.`,
      confirmLabel: 'Remove',
      tone: 'danger',
    });
    if (!sure) return;
    setRefusal(null);
    await removeOwnSound().catch((error: unknown) => setRefusal(sentence(error)));
  };

  return (
    <Group
      title="A sound of your own"
      description="Plays on this screen instead of the channel’s sound, for the severities you tick. Where the channel’s sound is None it stays silent."
    >
      {!canKeep && !own ? (
        <p className={shared.note}>
          This {keeper} does not keep files for this page{!desktop && ' (a private window may not)'}, so a sound of your own
          cannot be kept here.
        </p>
      ) : (
        <>
          <Setting
            label={own ? own.name : 'No sound of your own'}
            help={
              own
                ? `${formatDuration(own.duration_ms)}, ${formatBytes(own.bytes)}. It is kept by this ${keeper} and never leaves it.`
                : `At most ${formatDuration(OWN_SOUND_MAX_MS)} and ${formatBytes(OWN_SOUND_MAX_BYTES)}. It is kept by this ${keeper} and never leaves it.`
            }
            error={refusal ?? problem}
          >
            <div className={shared.row}>
              {own && (
                <Button icon={Play} onClick={() => void play('own')}>
                  Play it here
                </Button>
              )}
              <Button icon={FileUp} loading={reading} onClick={() => input.current?.click()}>
                {own ? 'Choose another…' : 'Choose a sound…'}
              </Button>
              {own && (
                <Button icon={Trash} onClick={() => void remove(own.name)}>
                  Remove…
                </Button>
              )}
            </div>
            <Result>{own && heard}</Result>
            <input
              ref={input}
              hidden
              type="file"
              // Some systems call an Ogg file a video or nothing at all.
              accept="audio/*,.ogg,.oga,.opus,.mp3,.wav,.flac,.m4a,.aac"
              aria-label="Sound file"
              onChange={(event) => {
                const file = event.target.files?.[0];
                // Emptied, or the same file chosen again would be no change.
                event.target.value = '';
                if (file) void choose(file);
              }}
            />
          </Setting>
          {own && (
            <Setting
              label="Plays for"
              help="An alert of another severity keeps its channel’s sound."
              error={own.severities.length === 0 && 'No severity is ticked, so it never plays.'}
              saved={saved === 'own_sound'}
            >
              <div role="group" aria-label="Severities it plays for" className={styles.severities}>
                {SEVERITIES.map((severity) => (
                  <Checkbox
                    key={severity}
                    checked={own.severities.includes(severity)}
                    onChange={(event) =>
                      change({
                        own_sound: {
                          ...own,
                          severities: SEVERITIES.filter((other) =>
                            other === severity ? event.target.checked : own.severities.includes(other),
                          ),
                        },
                      })
                    }
                  >
                    {severityLabel(severity)}
                  </Checkbox>
                ))}
              </div>
            </Setting>
          )}
        </>
      )}
    </Group>
  );
}

const sentence = (error: unknown) => (error instanceof Error ? error.message : String(error));
