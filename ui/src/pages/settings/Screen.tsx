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

import { BellOff, Check, ChevronDown, FileUp, Moon, Play, Trash, Volume2, VolumeOff, VolumeX } from 'lucide-react';
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { Link } from 'react-router';
import { useConnection } from '@/api/connection';
import { useRpc } from '@/api/hooks';
import type { ChannelRow, ScreenSettings, ScreenSound, Severity, Weekday } from '@/api/types/monitor';
import {
  askForBrowserNotifications,
  canKeepOwnSound,
  chooseVoice,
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
import { Icon, type LucideIcon } from '@/design/Icon';
import { RadioGroup } from '@/design/RadioGroup';
import { SearchInput } from '@/design/SearchInput';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import { Slider } from '@/design/Slider';
import { StatusPill } from '@/design/StatusPill';
import { Switch } from '@/design/Switch';
import type { StatusTone } from '@/design/tone';
import { cx } from '@/lib/cx';
import { formatBytes, formatDuration, formatPercent, plural } from '@/lib/format';
import { formatShortcut } from '@/lib/keyboard';
import { compareNatural } from '@/lib/net';
import { storageKey } from '@/lib/storage';
import { formatTime } from '@/lib/time';
import { SEVERITIES, severityLabel } from '@/pages/monitoring/vocab';
import { Group, Setting } from './parts';
import styles from './Screen.module.css';
import shared from './Settings.module.css';

type ScreenChannel = ChannelRow & { screen: ScreenSettings };
type Choices = Omit<ThisScreenPrefs, 'v'>;

/** What every part of the section is given. */
interface Part {
  prefs: ThisScreenPrefs;
  /** Changes some of this screen's choices, and says "Saved" beside the first of them. */
  change: (patch: Partial<Choices>) => void;
  /** The choice just kept. */
  saved: keyof Choices | null;
  desktop: boolean;
}

export function Screen() {
  const desktop = useIsDesktop();
  const [prefs, setPrefs] = useThisScreen();
  // The query Monitoring and the shell read: one list, so all of them agree.
  const query = useRpc<ChannelRow[]>('notify.channels.list', undefined, { invalidateOn: ['monitor.status_changed'] });
  const channels = useMemo(() => query.data && screenChannels(query.data), [query.data]);
  const state = useSoundState();
  const gate = useGate();
  const now = useSteadyWhilePressed({ state, gate, prefs, channels });
  const [kept] = useState(browserKeepsChoices);
  const [saved, confirmSaved] = useQuietConfirmation();

  const part: Part = {
    prefs,
    change: (patch) => {
      setPrefs(patch);
      if (kept) confirmSaved(Object.keys(patch)[0] as keyof Choices);
    },
    saved,
    desktop,
  };
  /** The channels that ring here; undefined while the engine has not said which there are. */
  const ringing = channels && listened(channels, prefs, desktop).filter((channel) => channel.enabled);

  return (
    <div className={cx(shared.stack, styles.screen)}>
      <Kept desktop={desktop} kept={kept} />
      {query.isError && (
        <ErrorState
          size="compact"
          title={
            channels
              ? `The screen channels could not be read again. They are shown as they were at ${formatTime(query.dataUpdatedAt)}`
              : 'The screen channels could not be read'
          }
          error={query.error}
          onRetry={() => void query.refetch()}
        />
      )}
      {channels ? <Now now={now} desktop={desktop} /> : query.isPending && <Skeleton height={54} shape="block" />}
      {!desktop && <Listening {...part} channels={channels} />}
      <Sound {...part} gate={gate} />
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
    .sort((a, b) => compareNatural(a.name, b.name));
}

/** Those this screen listens to: in the desktop every one, in a browser what was chosen. */
function listened(channels: readonly ScreenChannel[], { listen }: ThisScreenPrefs, desktop: boolean): readonly ScreenChannel[] {
  if (desktop || listen === 'all') return channels;
  const chosen = new Set(listen);
  return channels.filter(({ id }) => chosen.has(id));
}

/** Names in a sentence — "Night shift or Workshop" — or their number, where nobody would read them. */
function anyOf(channels: readonly ScreenChannel[]): string {
  if (channels.length > 3) return `any of ${plural(channels.length, 'channel')}`;
  return new Intl.ListFormat('en-GB', { type: 'disjunction' }).format(channels.map(({ name }) => name));
}

/** Whether an alert on it ever sounds: the channel has a sound for each severity, and that can be None. */
const canSound = ({ min_severity: floor, screen: { sounds } }: ScreenChannel) =>
  SEVERITIES.slice(0, SEVERITIES.indexOf(floor) + 1).some((severity) => sounds[severity] !== 'none');

/** The end of an alert has a sound of its own, also on a channel that has none for the alert. */
const endSounds = ({ screen }: ScreenChannel) => screen.resolved !== 'none';

/** The channel a sample's words name: the first that rings here. Where none does they name none. */
const exampleOf = (ringing: readonly ScreenChannel[] | undefined) => ringing?.[0]?.name ?? '';

function RulesLink() {
  return <Link to="/monitoring/rules">Monitoring → Rules</Link>;
}

// ---------------------------------------------------------------- where kept

/** Whether anything is kept for the page: with site data blocked it is not, nor in some private windows. */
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
        until it is closed. They change nothing for anybody else.
      </p>
    );
  }
  return (
    <p className={styles.kept}>
      These choices are kept by this {keeper} on this computer and change nothing for anybody else.
      {desktop && (
        <>
          {' '}
          The desktop application listens to every screen channel; the channels are set up in <RulesLink />.
        </>
      )}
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

/**
 * What the card shows, held from a press until its click. The first press
 * anywhere on the page turns sound on at its very start: the card would
 * change under the finger, everything below it move, and the click miss what
 * was pressed.
 */
function useSteadyWhilePressed(moment: Moment): Moment {
  const [held, setHeld] = useState<Moment | null>(null);
  const latest = useRef(moment);
  useEffect(() => {
    latest.current = moment;
  });
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const letGoIn = (ms: number) => {
      clearTimeout(timer);
      timer = setTimeout(() => setHeld(null), ms);
    };
    const listeners: Record<string, () => void> = {
      pointerdown: () => {
        if (latest.current.state !== 'waiting_for_click') return;
        setHeld(latest.current);
        // For a press whose end the page never hears of: the list of a `<select>` takes it.
        letGoIn(2_000);
      },
      // A finger's click follows its release by a moment.
      pointerup: () => letGoIn(400),
      pointercancel: () => letGoIn(400),
      click: () => letGoIn(0),
    };
    const options = { capture: true, passive: true };
    for (const [type, listener] of Object.entries(listeners)) window.addEventListener(type, listener, options);
    return () => {
      clearTimeout(timer);
      for (const [type, listener] of Object.entries(listeners)) window.removeEventListener(type, listener, options);
    };
  }, []);
  return held ?? moment;
}

/** A time of day, as the status bar writes it: `14:30`. */
const hhmm = (at: number) => formatTime(at).slice(0, 5);

const LONGEST_MUTE_MS = Math.max(...MUTE_CHOICES.map(({ ms }) => (ms === 'manual' ? 0 : ms)));

/**
 * Until when this screen is muted, in words; null when it is not. One with
 * more than the longest mute left was chosen on a clock put right since, and
 * silences nothing.
 */
function mutedUntil({ muted_until: until }: ThisScreenPrefs): string | null {
  if (until === 'manual') return 'until you unmute it';
  const left = (until ?? 0) - Date.now();
  return until !== null && left > 0 && left <= LONGEST_MUTE_MS ? `until ${hhmm(until)}` : null;
}

interface Line {
  tone: StatusTone;
  icon: LucideIcon;
  label: string;
  text: ReactNode;
}

/** What this screen's sound does now, and why: the status bar's words, with room for the reason. */
function lineOf({ state, gate, prefs, channels = [] }: Moment, desktop: boolean): Line {
  const mine = listened(channels, prefs, desktop);
  const ringing = mine.filter((channel) => channel.enabled);
  switch (state) {
    case 'on': {
      const audible = ringing.filter(canSound);
      const quietAtTimes = audible.some((channel) => channel.screen.quiet);
      return {
        tone: 'ok',
        icon: Volume2,
        label: 'Sound on',
        text:
          audible.length > 0
            ? `An alert on ${anyOf(audible)} makes its sound here${quietAtTimes ? ', outside its channel’s quiet hours' : ''}.`
            : `An alert on ${anyOf(ringing)} is shown here without a sound: its channel has None for it.`,
      };
    }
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
        text: `${prefs.sound ? 'The volume below is 0' : 'Sound is switched off below'}, so alerts make no sound and are not spoken here. They are still shown.`,
      };
    case 'unavailable':
      return {
        tone: 'warn',
        icon: VolumeOff,
        label: desktop ? 'No sound in this window' : 'No sound in this browser',
        text: `${desktop ? 'This computer’s web view cannot play sound.' : 'This browser cannot play sound from a page.'} Alerts are shown either way.`,
      };
    case 'no_channel':
      return { tone: 'warn', icon: BellOff, label: 'Nothing rings here', text: whyNothingRings(channels, mine) };
  }
}

/** For the hours in which every channel here is quiet: each until its own end of them. */
function quietNow(channels: readonly ScreenChannel[]): string {
  if (channels.length > 3) return `All ${plural(channels.length, 'channel')} this screen listens to are in their quiet hours.`;
  const each = channels.map(({ name, screen: { quiet, sounds } }) => {
    const still = quiet?.keep === 'critical' && sounds.critical !== 'none';
    return `${name} until ${quiet?.to}${still ? ' (critical alerts still sound)' : ''}`;
  });
  return `Quiet now: ${each.join(', ')}.`;
}

function whyNothingRings(channels: readonly ScreenChannel[], mine: readonly ScreenChannel[]): ReactNode {
  const so = 'so no alert makes a sound or shows its strip here.';
  if (channels.length === 0) {
    return (
      <>
        There is no screen channel, {so} Add one, of the kind Screens, in <RulesLink />.
      </>
    );
  }
  if (mine.length === 0) return `No channel is ticked below, ${so}`;
  return (
    <>
      {mine.length === channels.length ? 'Every screen channel' : 'Every channel ticked below'} is switched off in{' '}
      <RulesLink />, {so}
    </>
  );
}

/** The card at the top: what sound does here now, and what can be done about it at once. */
function Now({ now, desktop }: { now: Moment; desktop: boolean }) {
  const [turningOn, setTurningOn] = useState(false);
  const [refused, setRefused] = useState(false);
  const { tone, icon, label, text } = lineOf(now, desktop);
  const waiting = now.state === 'waiting_for_click';
  if (refused && !waiting) setRefused(false);
  const offline = useConnection((connection) => connection.state === 'offline');
  const muted = mutedUntil(now.prefs);
  // Where nothing would sound anyway, there is nothing to mute.
  const mutable = !(['unavailable', 'off_here', 'no_channel'] as SoundState[]).includes(now.state);
  // The mutes opened by the very first press were hung where their button was, and the card has changed since.
  // What floats looks for its place again when the window changes its size.
  useLayoutEffect(() => void window.dispatchEvent(new Event('resize')), [waiting]);

  const turnOn = async () => {
    setTurningOn(true);
    setRefused(!(await turnOnSound()));
    setTurningOn(false);
  };

  return (
    <Place label="Sound on this screen now" className={styles.now} tone={tone}>
      <div role="status" className={styles.nowText}>
        <StatusPill tone={tone} icon={icon}>
          {label}
        </StatusPill>
        <p>
          {refused ? stillNoSound(desktop) : text}
          {muted && now.state !== 'muted' && ` This screen is also muted ${muted}.`}
          {offline && ' The engine is offline: no new alert reaches this screen until it is back.'}
        </p>
      </div>
      {/* There also without a button: its row stays, and the switch that took the button away stays under the pointer. */}
      <div className={styles.actions}>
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
        {mutable && (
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
        )}
      </div>
    </Place>
  );
}

const stillNoSound = (desktop: boolean) =>
  desktop
    ? 'This window still cannot play sound. Check this computer’s sound output, then try again. Alerts are shown either way.'
    : 'This browser still does not let the page play sound. Allow sound for this site in the browser’s own settings, then try again. Alerts are shown either way.';

/**
 * A place one of whose buttons goes away once it was pressed: "Unmute" has
 * nothing left to do. The browser would drop the focus on the page, whose top
 * the next Tab starts from; the place takes it, and a screen reader reads what
 * it says now. Not the button beside it: a key still held down would press it.
 */
function Place({
  label,
  className,
  tone,
  children,
}: {
  label: string;
  className?: string;
  tone?: StatusTone;
  children: ReactNode;
}) {
  const place = useRef<HTMLDivElement>(null);
  const focused = useRef<Element | null>(null);
  useLayoutEffect(() => {
    if (!focused.current || focused.current.isConnected) return;
    focused.current = null;
    if (!document.activeElement || document.activeElement === document.body) place.current?.focus({ preventScroll: true });
  });
  return (
    <div
      ref={place}
      role="group"
      aria-label={label}
      className={className}
      data-tone={tone}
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

/** Above this many channels a person looks one up by its name rather than down the list. */
const MANY_CHANNELS = 10;

function Listening({ prefs, change, saved, channels }: Part & { channels: readonly ScreenChannel[] | undefined }) {
  const [find, setFind] = useState('');
  /** The ticks there were before "Every screen channel" was chosen, for whoever changes their mind. */
  const [ticksBefore, setTicksBefore] = useState<string[]>([]);
  const { listen } = prefs;
  const every = listen === 'all';
  const chosen = new Set(every ? [] : listen);
  const ticked = (id: string) => every || chosen.has(id);
  // Written from the channels there are: the id of a deleted one goes with the next change.
  const idsWhere = (keep: (id: string) => boolean) => (channels ?? []).map(({ id }) => id).filter(keep);

  const choose = (choice: string) => {
    if (choice === 'every') {
      if (!every) setTicksBefore(listen);
      change({ listen: 'all' });
      return;
    }
    const before = idsWhere((id) => ticksBefore.includes(id));
    // From every one to the same ones by name: what rings changes with the first tick, not before.
    change({ listen: before.length > 0 ? before : idsWhere(() => true) });
  };

  const many = (channels?.length ?? 0) > MANY_CHANNELS;
  const shown = (channels ?? []).filter(({ name }) => !many || name.toLowerCase().includes(find.trim().toLowerCase()));

  return (
    <Group
      title="What this screen listens to"
      description={
        <>
          Rules send alerts to screen channels, and a screen rings for the channels it listens to. The channels are set up
          in <RulesLink />.
        </>
      }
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
              // There is nothing to tick while the channels are not known.
              disabled: !channels,
            },
          ]}
        />
        {many && <SearchInput aria-label="Find a channel" className={styles.find} value={find} onChange={setFind} />}
        {channels && channels.length > 0 && (
          <ul className={styles.channels} aria-label="Screen channels">
            {shown.map((channel) => (
              <li key={channel.id}>
                <Checkbox
                  className={styles.channel}
                  checked={ticked(channel.id)}
                  onChange={(event) =>
                    change({ listen: idsWhere((id) => (id === channel.id ? event.target.checked : ticked(id))) })
                  }
                >
                  {channel.name}
                  <span className={styles.channelFacts}>{channelFacts(channel).join(' · ')}</span>
                </Checkbox>
              </li>
            ))}
            {shown.length === 0 && <li className={styles.noMatch}>No screen channel has “{find.trim()}” in its name.</li>}
          </ul>
        )}
        {!channels && !every && (
          <p className={shared.muted}>
            {plural(listen.length, 'channel is', 'channels are')} ticked. They are shown here once the screen channels have
            been read.
          </p>
        )}
      </div>
      {/* Under the choice, as in every row, where its line is kept free: beside the heading it would narrow the text above the ticks. */}
      <span className={shared.saved} data-show={saved === 'listen' || undefined} aria-live="polite">
        {saved === 'listen' && (
          <>
            <Icon icon={Check} size={12} /> Saved
          </>
        )}
      </span>
    </Group>
  );
}

/** What a person choosing among channels wants to know of one, in the words of Monitoring → Rules. */
function channelFacts(channel: ScreenChannel): string[] {
  const { enabled, min_severity: floor, screen: { speak, quiet } } = channel;
  const facts = [
    floor === 'critical' ? 'Critical only' : floor === 'info' ? 'Every severity' : `${severityLabel(floor)} and above`,
  ];
  if (!canSound(channel)) facts.push(endSounds(channel) ? 'Sounds only for resolved alerts' : 'Makes no sound');
  // What is said is said with its sound, and without one not at all.
  if (speak && (canSound(channel) || endSounds(channel))) facts.push('Speaks');
  if (quiet) {
    const on = quiet.days.length < 7 ? ` on ${quiet.days.map((day) => WEEKDAY[day]).join(', ')}` : '';
    facts.push(`Quiet ${quiet.from} to ${quiet.to}${on}${quiet.keep === 'critical' ? ', but for critical alerts' : ''}`);
  }
  if (!enabled) facts.push('Switched off');
  return facts;
}

const WEEKDAY: Record<Weekday, string> = { mon: 'Mon', tue: 'Tue', wed: 'Wed', thu: 'Thu', fri: 'Fri', sat: 'Sat', sun: 'Sun' };

// -------------------------------------------------------------------- sound

const SAMPLES: readonly { value: Exclude<ScreenSound, 'none'>; label: string }[] = [
  { value: 'siren', label: 'Siren' },
  { value: 'alarm', label: 'Alarm' },
  { value: 'double', label: 'Double beep' },
  { value: 'chime', label: 'Chime' },
];

/**
 * What makes this browser let the page sound by itself, in the words of its
 * own settings. The per-site Sound was tried, in Chromium 159; what Edge and
 * Firefox call it is from what is written about them.
 */
function howToAllow(): string {
  const agent = navigator.userAgent;
  const forMany = 'for many computers there is the policy AutoplayAllowlist.';
  if (agent.includes('Edg/')) return `add this site to Allow, under Media autoplay in Edge’s settings; ${forMany}`;
  // Not "beside the address": Firefox puts its button there only once it has stopped a page that tried.
  if (agent.includes('Firefox/')) {
    return `set Autoplay to Allow Audio and Video in Page Info (${formatShortcut('mod+i').join('+')}), under Permissions.`;
  }
  if (agent.includes('Chrome/')) return `set Sound to Allow in this site’s settings, beside the address; ${forMany}`;
  return 'look for autoplay in its settings for this site.';
}

/**
 * That the browser refused stays true until the page loads again: the first
 * click ends the wait, and going to another section is no answer either. Only
 * a page that was on this section by then can know.
 */
let refusedAtLoad = false;

function Sound({ prefs, change, saved, desktop, gate }: Part & { gate: GateSnapshot }) {
  const [sample, setSample] = useState(SAMPLES[0]!.value);
  const [heard, play] = useSample(prefs, desktop);
  const tabs = useElectionMode();
  if (gate.reason === 'policy') refusedAtLoad = true;

  return (
    <Group title="Sound">
      <Setting
        narrow
        label="Sound on this screen"
        help="With it off, alerts make no sound and are not spoken here. They are still shown."
        saved={saved === 'sound'}
      >
        <Switch
          aria-label="Sound on this screen"
          checked={prefs.sound}
          onChange={(event) => change({ sound: event.target.checked })}
        />
      </Setting>

      <Setting
        label="Volume"
        help="For sounds and spoken lines here, within this computer’s own volume. A sample plays on this screen only, also while sound is muted or off."
        saved={saved === 'volume'}
      >
        <Slider
          aria-label="Volume"
          value={prefs.volume}
          step={5}
          formatValue={formatPercent}
          onChange={(volume) => change({ volume })}
        />
        <div className={styles.actions}>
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
          help={`For a wall screen, which nobody clicks after it reloads. The browser has to allow it: ${howToAllow()} It takes effect when this page next loads.`}
          error={
            prefs.start_without_click && refusedAtLoad
              ? `This browser did not allow it when this page loaded. To allow it, ${howToAllow()} Then load this page again.`
              : undefined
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
          This browser gives its tabs no way to agree on which of them plays, so each one with Nocturne open makes the sound.
          Keep one open.
        </p>
      )}
    </Group>
  );
}

/**
 * What a press came to, until what it was about has changed: that one voice
 * stayed silent, or one file was played, says nothing of the next. Forgotten,
 * not hidden: a file taken away and chosen again looks the same as before.
 */
function useOutcome(about: string): [string | null, (words: string | null) => void] {
  const [outcome, setOutcome] = useState<{ about: string; words: string | null }>({ about, words: null });
  if (outcome.about !== about) setOutcome({ about, words: null });
  return [outcome.words, (words) => setOutcome({ about, words })];
}

/** Plays a sample on this screen, and what became of it, in words that say where to look next. */
function useSample(
  prefs: ThisScreenPrefs,
  desktop: boolean,
  about = '',
): [string | null, (sound: ScreenSound | 'own') => Promise<void>] {
  const [heard, setHeard] = useOutcome(about);
  return [heard, async (sound) => setHeard(sampleWords(await playSample(sound), sound, prefs.volume, desktop))];
}

function sampleWords(result: SampleResult, sound: ScreenSound | 'own', volume: number, desktop: boolean): string {
  switch (result) {
    case 'played':
      return heardAt('Played', volume, desktop);
    case 'waiting_for_click':
      return desktop
        ? 'This window could not play it. Check this computer’s sound output, then try again.'
        : 'This browser did not let the page play it. Allow sound for this site in the browser’s own settings, then try again.';
    case 'unavailable':
      if (sound === 'own') return 'It could not be played. Choose the file again.';
      return desktop ? 'This computer’s web view cannot play sound.' : 'This browser cannot play sound from a page.';
  }
}

/** The page cannot know whether anybody heard it; it can say where else to look. */
function heardAt(done: 'Played' | 'Said', volume: number, desktop: boolean): string {
  // Still true once the volume has been raised beside it.
  if (volume === 0) return 'The volume was 0, so there was nothing to hear.';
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

/**
 * Browsers load their voices late, once asked, and never say that there are
 * none: an empty list is believed this long after the section's code came. The
 * shell had asked by then.
 */
const VOICES_LATE_MS = 1_500;
const LOADED_AT = performance.now();

/** No voice's `voiceURI` is empty, so this stands for "none chosen". */
const AUTOMATIC = '';

const isEnglish = (lang: string) => /^en(?:[-_]|$)/i.test(lang);
/** Android writes `en_GB`. */
const languageOf = ({ lang }: SpeechSynthesisVoice) => lang.replace('_', '-');

function Speech({ prefs, change, saved, desktop, ringing }: Part & { ringing: readonly ScreenChannel[] | undefined }) {
  const voices = useLocalVoices();
  const [waited, setWaited] = useState(() => performance.now() - LOADED_AT > VOICES_LATE_MS);
  const [saying, setSaying] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setWaited(true), VOICES_LATE_MS);
    return () => clearTimeout(timer);
  }, []);

  const none = voices === null || (voices.length === 0 && waited);
  /** The one that speaks here now. */
  const voice = chooseVoice(voices ?? [], prefs.voice);
  const [heard, setHeard] = useOutcome(voice?.voiceURI ?? '');
  const gone = voice !== null && prefs.voice !== null && voice.voiceURI !== prefs.voice;

  const say = async (voice: SpeechSynthesisVoice) => {
    setHeard(null);
    setSaying(true);
    const said = await sayHere(testSpokenLine(exampleOf(ringing)), voice, prefs.volume);
    setSaying(false);
    if (said !== null) setHeard(said ? heardAt('Said', prefs.volume, desktop) : 'This voice did not speak. Choose another one.');
  };

  return (
    <Group title="Speech">
      <Setting
        narrow
        label="Say alerts aloud"
        help={none ? whyNoVoice(voices === null, desktop) : <WhatIsSaid prefs={prefs} ringing={ringing} />}
        saved={saved === 'speech'}
      >
        <Switch
          aria-label="Say alerts aloud"
          checked={prefs.speech && !none}
          disabled={none}
          onChange={(event) => change({ speech: event.target.checked })}
        />
      </Setting>

      {voice && voices && (
        <Setting
          label="Voice"
          help="Only voices that speak on this computer itself: an online one would be sent the words."
          error={gone ? 'The voice chosen here is no longer on this computer, so the automatic one speaks. Choose another.' : undefined}
          saved={saved === 'voice'}
        >
          <Select
            aria-label="Voice"
            value={prefs.voice ?? AUTOMATIC}
            onChange={(event) => change({ voice: event.target.value === AUTOMATIC ? null : event.target.value })}
          >
            <VoiceOptions voices={voices} gone={gone ? prefs.voice : null} />
          </Select>
          <div className={styles.actions}>
            <Button icon={Play} loading={saying} onClick={() => void say(voice)}>
              Hear it here
            </Button>
          </div>
          <Result>{heard}</Result>
        </Setting>
      )}
    </Group>
  );
}

function whyNoVoice(cannotSpeak: boolean, desktop: boolean): string {
  const here = desktop ? 'This computer’s web view' : 'This browser';
  if (cannotSpeak) return `${here} cannot speak, so nothing is said on this screen.`;
  return `${here} offers no voice that speaks on this computer itself, and Nocturne never sends an alert to an online one. Voices are added in this computer’s own settings (in Windows: Time & language → Speech).`;
}

/** Whether an alert is said is its channel's choice as well: which of those that ring here speak. */
function WhatIsSaid({ prefs, ringing }: { prefs: ThisScreenPrefs; ringing: readonly ScreenChannel[] | undefined }) {
  if (!prefs.sound || prefs.volume === 0) return 'Nothing is said while sound is off on this screen.';
  const speaking = ringing?.filter((channel) => channel.screen.speak);
  if (!speaking) return 'An alert is said once, with its first sound, if its channel speaks.';
  const heard = speaking.filter(canSound);
  if (heard.length > 0) return `An alert on ${anyOf(heard)} is said once, with its first sound.`;
  if (speaking.length > 0) return `An alert on ${anyOf(speaking)} is not said here: it is said with its sound, and its channel has None for it.`;
  return (
    <>
      None of the channels that ring here speaks. Turn on Speak for one in <RulesLink />.
    </>
  );
}

function VoiceOptions({ voices, gone }: { voices: readonly SpeechSynthesisVoice[]; gone: string | null }) {
  const groups = [
    { label: 'English', voices: voices.filter(({ lang }) => isEnglish(lang)) },
    { label: 'Other languages', voices: voices.filter(({ lang }) => !isEnglish(lang)) },
  ];
  return (
    <>
      <option value={AUTOMATIC}>Automatic ({chooseVoice(voices, null)?.name})</option>
      {gone !== null && (
        <option value={gone} disabled>
          The voice chosen before
        </option>
      )}
      {groups
        .filter((group) => group.voices.length > 0)
        .map((group) => (
          <optgroup key={group.label} label={group.label}>
            {[...group.voices]
              .sort((a, b) => languageOf(a).localeCompare(languageOf(b)) || a.name.localeCompare(b.name))
              .map((voice, index) => (
                // Two voices of one computer can share a `voiceURI`.
                <option key={`${index} ${voice.voiceURI}`} value={voice.voiceURI}>
                  {voice.name} ({languageOf(voice)})
                </option>
              ))}
          </optgroup>
        ))}
    </>
  );
}

/** A voice that has not begun by then says nothing. */
const SILENT_MS = 15_000;
/** Behind others it is given that long so many times over: three alerts can take longer to say than once. */
const TURNS = 4;

/** The line being said. Chromium forgets an utterance nothing refers to, and then never says that it ended. */
let saidHere: SpeechSynthesisUtterance | null = null;

/**
 * Says a line on this computer with `voice` — always one of the local ones —
 * and answers, when it is over, whether it was said, or null where it was
 * called off before it began. It cuts nothing short: an alert's line that is
 * being said ends first, and one that comes meanwhile follows.
 */
function sayHere(text: string, voice: SpeechSynthesisVoice, volume: number): Promise<boolean | null> {
  return new Promise((resolve) => {
    const line = new SpeechSynthesisUtterance(text);
    line.voice = voice;
    line.lang = voice.lang;
    line.volume = volume / 100;
    let late: ReturnType<typeof setTimeout>;
    const over = (said: boolean | null) => {
      clearTimeout(late);
      saidHere = null;
      resolve(said);
    };
    let turns = speechSynthesis.speaking ? TURNS : 1;
    const silent = () => {
      turns -= 1;
      if (turns > 0 && speechSynthesis.pending) late = setTimeout(silent, SILENT_MS);
      else over(false);
    };
    late = setTimeout(silent, SILENT_MS);
    line.onstart = () => {
      clearTimeout(late);
      // Some engines never say that a line has ended.
      late = setTimeout(() => over(true), text.length * 120);
    };
    line.onend = () => over(true);
    // Cut short or called off, by a mute for one, is not a voice that does not work.
    line.onerror = ({ error }) => over(error === 'canceled' ? null : error === 'interrupted');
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
        help="While alerts ring here and the page is hidden, the tab’s title counts them and its icon changes."
        saved={saved === 'title_mark'}
      >
        <Switch
          aria-label="Mark the tab"
          checked={prefs.title_mark}
          onChange={(event) => change({ title_mark: event.target.checked })}
        />
      </Setting>
      <BrowserNotifications prefs={prefs} change={change} saved={saved} channel={exampleOf(ringing)} />
    </Group>
  );
}

/** Not for the desktop application, whose `Notification` is a stand-in that the page may not touch. */
function BrowserNotifications({ prefs, change, saved, channel }: Omit<Part, 'desktop'> & { channel: string }) {
  const access = useNotificationAccess();
  const [asking, setAsking] = useState(false);
  const [unanswered, setUnanswered] = useState(false);
  const [shown, setShown] = useOutcome(`${access} ${prefs.browser_notifications}`);
  const label = 'Browser notifications';

  const ask = async () => {
    setAsking(true);
    setUnanswered((await askForBrowserNotifications()) === 'default');
    setAsking(false);
  };
  const showOne = () => {
    const { title, body } = testNotificationWords(channel);
    try {
      const notification = new Notification(title, { body });
      notification.onclick = () => {
        window.focus();
        notification.close();
      };
      setShown('One is on its way.');
    } catch {
      // Chrome on Android lets only an installed application show them.
      setShown('This browser shows notifications only for installed applications, so this page cannot show any.');
    }
  };

  return (
    <Setting narrow={access !== 'default'} label={label} help={ABOUT_NOTIFICATIONS[access]} saved={saved === 'browser_notifications'}>
      <Place label={label} className={styles.actions}>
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
      <Result>
        {shown}
        {access === 'default' && asking && 'Answer the browser’s question, beside the address.'}
        {access === 'default' && !asking && unanswered && 'The browser’s question was closed without an answer.'}
      </Result>
    </Setting>
  );
}

const WHEN_NOTIFIED =
  'The channel says when: while this window is not in front, unless it is set otherwise. This computer may keep them in its history and show them on its locked screen.';

const ABOUT_NOTIFICATIONS: Record<ReturnType<typeof useNotificationAccess>, string> = {
  default: WHEN_NOTIFIED,
  granted: `${WHEN_NOTIFIED} If none appears, this computer’s own settings hold them back (in Windows: System → Notifications).`,
  denied:
    'This browser was told to show none for this site. Allow them in the site’s settings, beside the address; this page notices by itself.',
  insecure:
    'None here: a browser shows them only for a page opened over HTTPS, and this one came over plain HTTP. The server offers HTTPS when it is started with --tls-cert and --tls-key.',
  unsupported: 'None here: this browser has no notifications for pages.',
  desktop: '',
};

// --------------------------------------------------------- a sound of one's own

/** What a sound of one's own is for, until the person says otherwise. */
const OWN_SOUND_FOR: readonly Severity[] = ['critical', 'high'];

function OwnSound({ prefs, change, saved, desktop }: Part) {
  const [canKeep] = useState(canKeepOwnSound);
  const [reading, setReading] = useState(false);
  const [refusal, setRefusal] = useState<string | null>(null);
  const { problem } = useOwnSoundProblem();
  const input = useRef<HTMLInputElement>(null);
  const own = prefs.own_sound;
  // All but the ticks tells one file from the next, also from one that only looks the same.
  const [heard, play] = useSample(prefs, desktop, JSON.stringify({ ...own, severities: null }));
  const keeper = desktop ? 'installation' : 'browser';

  /** Both of these reject with the sentence to show. */
  const attempt = async (work: Promise<unknown>) => {
    setRefusal(null);
    await work.catch((error: Error) => setRefusal(error.message));
  };
  const choose = async (file: File) => {
    setReading(true);
    await attempt(saveOwnSound(file, own?.severities ?? OWN_SOUND_FOR));
    setReading(false);
  };
  const remove = async (name: string) => {
    const sure = await confirm({
      title: `Remove “${name}”?`,
      description: `The channels’ own sounds play here again. The copy this ${keeper} keeps is deleted; the file it was chosen from is not touched.`,
      confirmLabel: 'Remove',
      tone: 'danger',
    });
    if (sure) await attempt(removeOwnSound());
  };

  return (
    <Group
      title="A sound of your own"
      description="Plays on this screen instead of a channel’s sound, for the severities you tick. Where a channel’s sound is None, nothing plays."
    >
      {!canKeep && !own ? (
        <p className={shared.note}>
          This {keeper} does not keep files for this page{!desktop && ' (a private window may not)'}, so a sound of your own
          cannot be used here.
        </p>
      ) : (
        <Setting
          label="Sound file"
          help={
            own
              ? `${own.name}: ${formatDuration(own.duration_ms)}, ${formatBytes(own.bytes)}. This ${keeper} keeps a copy, which never leaves it.`
              : `None yet. At most ${OWN_SOUND_MAX_MS / 1_000} seconds and ${formatBytes(OWN_SOUND_MAX_BYTES)}. This ${keeper} keeps a copy, which never leaves it.`
          }
          error={refusal ?? problem}
        >
          <div className={styles.actions}>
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
          <Result>{heard}</Result>
          <input
            ref={input}
            hidden
            type="file"
            // By name as well: some systems call an Ogg file a video, or nothing at all.
            accept="audio/*,.ogg,.oga,.opus,.mp3,.wav,.flac,.m4a,.aac"
            onChange={(event) => {
              const file = event.target.files?.[0];
              // Emptied, or the same file chosen again would be no change.
              event.target.value = '';
              if (file) void choose(file);
            }}
          />
        </Setting>
      )}
      {own && (
        <Setting
          label="Plays for"
          help="Everything else keeps its channel’s sound: other severities, resolved alerts and tests."
          error={own.severities.length === 0 ? 'No severity is ticked, so it never plays.' : undefined}
          saved={saved === 'own_sound'}
        >
          <div role="group" aria-label="Severities it plays for" className={styles.severities}>
            {SEVERITIES.map((severity) => (
              <Checkbox
                key={severity}
                checked={own.severities.includes(severity)}
                // The file being read comes with the ticks there were when it was chosen.
                disabled={reading}
                onChange={(event) => {
                  const on = event.target.checked;
                  const severities = SEVERITIES.filter((other) => (other === severity ? on : own.severities.includes(other)));
                  change({ own_sound: { ...own, severities } });
                }}
              >
                {severityLabel(severity)}
              </Checkbox>
            ))}
          </div>
        </Setting>
      )}
    </Group>
  );
}
