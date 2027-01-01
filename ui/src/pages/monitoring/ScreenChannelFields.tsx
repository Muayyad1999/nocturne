/**
 * What a screen channel does where Nocturne is open: its sounds, how often
 * they repeat, what is said and shown outside the window, and when it keeps
 * quiet (`docs/dev/spec-local-alerts.md`, "Screen channels").
 *
 * These are the installation's choices, for every screen that listens. What
 * one screen does with them — mute, volume, voice, which channels it listens
 * to — is that screen's own, in Settings → This screen.
 */

import { Play } from 'lucide-react';
import { useId, useState, type ReactNode } from 'react';
import type { QuietHours, ScreenSound, Severity } from '@/api/types/monitor';
import {
  notificationWords,
  playSample,
  spokenLine,
  useIsDesktop,
  useThisScreen,
  type AlertWords,
  type SampleResult,
} from '@/app/LocalAlerts';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { formatDuration, formatPercent } from '@/lib/format';
import { repeatNumbers, type ChannelProblems, type ScreenForm } from './channelForm';
import { useChannels } from './data';
import styles from './ScreenChannelFields.module.css';
import { SCREEN_SOUNDS, SEVERITIES, severityLabel, severityRank, soundLabel, WEEKDAYS, weekdayLabel } from './vocab';

const SOUND_OPTIONS = SCREEN_SOUNDS.map((sound) => ({ value: sound, label: soundLabel(sound) }));

/** The alert the words are shown on: a rule Nocturne ships, and a title as the engine writes one. */
const EXAMPLE: AlertWords = {
  severity: 'critical',
  rule_name: 'Device down',
  device: 'CORE-SW1',
  title: 'Device down — CORE-SW1',
};

export interface ScreenChannelFieldsProps {
  /** The channel's id; undefined while it is a new one. */
  id: string | undefined;
  value: ScreenForm;
  onChange: (value: ScreenForm) => void;
  /** The channel's "Only from": what is below it never comes here. */
  floor: Severity;
  problems: ChannelProblems;
}

export function ScreenChannelFields({ id, value, onChange, floor, problems }: ScreenChannelFieldsProps) {
  const others = useChannels().data?.some((channel) => channel.kind === 'screen' && channel.enabled && channel.id !== id);
  const change = (patch: Partial<ScreenForm>) => onChange({ ...value, ...patch });
  return (
    <>
      <p className={styles.note}>
        Screens play only while a Nocturne window is open. Somebody who has to be woken needs an e-mail or a chat channel as
        well.
      </p>
      {/* Its test plays it alone: without this, whoever heard the test waits
          for a line or a sound that another channel has the say about. */}
      {others && (
        <p className={styles.note}>
          There are other screen channels. An alert that comes on several rings once, the way of the one with the highest
          “Only from”; where that is the same, of the first by name.
        </p>
      )}
      <Sounds value={value} change={change} floor={floor} />
      <Repeats value={value} change={change} floor={floor} problems={problems} />
      <Words value={value} change={change} />
      <Quiet value={value} change={change} problem={problems.quiet} />
    </>
  );
}

interface Part {
  value: ScreenForm;
  change: (patch: Partial<ScreenForm>) => void;
}

/** A named group of the form; its name is what a screen reader says on the way in. */
function Group({ title, hint, children }: { title: string; hint?: ReactNode; children: ReactNode }) {
  const id = useId();
  return (
    <section role="group" aria-labelledby={`${id}-title`} aria-describedby={hint ? `${id}-hint` : undefined} className={styles.group}>
      <h3 id={`${id}-title`} className={styles.title}>
        {title}
      </h3>
      {hint && (
        <p id={`${id}-hint`} className={styles.hint}>
          {hint}
        </p>
      )}
      {children}
    </section>
  );
}

// ------------------------------------------------------------------- sounds

function Sounds({ value, change, floor }: Part & { floor: Severity }) {
  const [heard, setHeard] = useState<string | null>(null);
  const [{ volume }] = useThisScreen();
  const desktop = useIsDesktop();

  const play = async (sound: ScreenSound) => {
    // Emptied first, so that the same words after a second press are read out again.
    setHeard(null);
    setHeard(sampleWords(await playSample(sound), volume, desktop));
  };

  const row = (id: string, label: string, sound: ScreenSound, set: (sound: ScreenSound) => void, note?: string) => (
    <div key={id} className={styles.sound}>
      <span className={styles.soundFor}>
        {label}
        {note && <span className={styles.soundNote}>{note}</span>}
      </span>
      <Select
        aria-label={`Sound for ${id}`}
        options={SOUND_OPTIONS}
        value={sound}
        onChange={(event) => set(event.target.value as ScreenSound)}
      />
      <Button
        icon={Play}
        aria-label={`Play the sound for ${id}`}
        disabled={sound === 'none'}
        onClick={() => void play(sound)}
      >
        Play
      </Button>
    </div>
  );

  return (
    <Group title="Sounds" hint="Play is heard on this screen only.">
      <div className={styles.sounds}>
        {SEVERITIES.map((severity) =>
          row(
            `${severityLabel(severity).toLowerCase()} alerts`,
            severityLabel(severity),
            value.sounds[severity],
            (sound) => change({ sounds: { ...value.sounds, [severity]: sound } }),
            severityRank(severity) > severityRank(floor) ? 'Not sent here' : undefined,
          ),
        )}
        {row('resolved alerts', 'Resolved', value.resolved, (resolved) => change({ resolved }))}
      </div>
      <p className={styles.result} aria-live="polite">
        {heard}
      </p>
    </Group>
  );
}

/** What a press on Play came to. The page cannot know whether anybody heard it, only where to look if not. */
function sampleWords(result: SampleResult, volume: number, desktop: boolean): string {
  switch (result) {
    case 'played':
      return volume === 0
        ? 'The volume of this screen is 0 (Settings → This screen), so there was nothing to hear.'
        : `Played at ${formatPercent(volume)}, this screen’s volume.`;
    case 'waiting_for_click':
      return desktop
        ? 'This window could not play it. Check this computer’s sound output, then try again.'
        : 'This browser did not let the page play it. Allow sound for this site in the browser’s own settings, then try again.';
    case 'unavailable':
      return desktop ? 'This computer’s web view cannot play sound.' : 'This browser cannot play sound from a page.';
  }
}

// ------------------------------------------------------------------ repeats

function Repeats({ value, change, floor, problems }: Part & { floor: Severity; problems: ChannelProblems }) {
  return (
    <Group title="Repeats">
      <Checkbox checked={value.repeats} onChange={(event) => change({ repeats: event.target.checked })}>
        Ring again until somebody acknowledges the alert
      </Checkbox>
      {value.repeats && (
        <>
          <div className={styles.row}>
            <Field label="Every" error={problems.repeat_every_s}>
              <Input
                aria-label="Seconds between rings"
                inputMode="numeric"
                autoComplete="off"
                trailing="seconds"
                value={value.repeat_every_s}
                onChange={(event) => change({ repeat_every_s: event.target.value })}
              />
            </Field>
            <Field label="At most" error={problems.repeat_max}>
              <Input
                aria-label="Rings in all"
                inputMode="numeric"
                autoComplete="off"
                trailing="times in all"
                value={value.repeat_max}
                onChange={(event) => change({ repeat_max: event.target.value })}
              />
            </Field>
            <Field label="For">
              <Select
                aria-label="Repeats are for"
                value={value.repeat_min_severity}
                options={SEVERITIES.map((severity) => ({
                  value: severity,
                  label: severity === 'critical' ? 'Critical only' : severity === 'info' ? 'Every severity' : `${severityLabel(severity)} and above`,
                }))}
                onChange={(event) => change({ repeat_min_severity: event.target.value as Severity })}
              />
            </Field>
          </div>
          <p className={styles.hint} aria-live="polite">
            {rhythm(value, floor)}
          </p>
        </>
      )}
    </Group>
  );
}

/** What the three numbers come to, for whoever does not want to multiply at night; empty while one is wrong. */
function rhythm(value: ScreenForm, floor: Severity): string {
  const { every, max } = repeatNumbers(value);
  if (every === null || max === null) return '';
  // The channel's floor keeps the rest away, whatever the repeats are for.
  const from = severityRank(value.repeat_min_severity) < severityRank(floor) ? value.repeat_min_severity : floor;
  const which = from === 'critical' ? 'A critical alert' : from === 'info' ? 'Every alert' : `An alert from ${severityLabel(from).toLowerCase()} up`;
  // Repeats do not give a sound to what has none: nobody is to count on ten rings of nothing.
  const reached = SEVERITIES.filter((severity) => severityRank(severity) <= severityRank(from));
  const mute = reached.filter((severity) => value.sounds[severity] === 'none').map((severity) => severityLabel(severity));
  if (mute.length === reached.length) return `${which} does not ring at all: its sound above is None.`;
  const but = mute.length > 0 ? ` Without a sound, and so without a ring: ${mute.join(', ').toLowerCase()}.` : '';
  if (max === 1) return `${which} rings once: one time in all leaves nothing to repeat.${but}`;
  return `${which} nobody acknowledges rings ${max} times over ${formatDuration((max - 1) * every * 1000)}, then falls silent; it stays on the strip.${but}`;
}

// ------------------------------------------------- what leaves the window

function Words({ value, change }: Part) {
  const deviceHelp = useId();
  const titleHelp = useId();
  const shown = notificationWords(EXAMPLE, value);
  return (
    <Group
      title="Speech and system notifications"
      hint="Both leave Nocturne’s window: a line is said into the room, and a notification stays in the computer’s history and can show on a locked screen."
    >
      <Checkbox checked={value.speak} onChange={(event) => change({ speak: event.target.checked })}>
        Speak: say each alert once, with its first sound
      </Checkbox>
      <Field
        label="System notification"
        hint="The desktop application shows them by itself. A browser does once it was allowed to on that screen, in Settings → This screen."
      >
        <Select
          aria-label="System notification"
          value={value.system_notification}
          options={[
            { value: 'away', label: 'Only while the window is away' },
            { value: 'always', label: 'Always' },
            { value: 'never', label: 'Never' },
          ]}
          onChange={(event) => change({ system_notification: event.target.value as ScreenForm['system_notification'] })}
        />
      </Field>
      <div className={styles.choice}>
        <Checkbox
          checked={value.include_device}
          aria-describedby={deviceHelp}
          onChange={(event) => change({ include_device: event.target.checked })}
        >
          Include the device’s name
        </Checkbox>
        <p id={deviceHelp} className={styles.hint}>
          It can be what the device calls itself.
        </p>
      </div>
      <div className={styles.choice}>
        <Checkbox
          checked={value.include_title}
          aria-describedby={titleHelp}
          onChange={(event) => change({ include_title: event.target.checked })}
        >
          Include the alert’s title
        </Checkbox>
        <p id={titleHelp} className={styles.hint} data-tone={value.include_title ? 'warn' : undefined}>
          Instead of the rule’s name. A title can hold what a device wrote: an interface’s name, or a line of its log with a
          user name in it — or a password somebody typed in the wrong place.
        </p>
      </div>
      <div className={styles.example} role="group" aria-label="Example">
        <p className={styles.hint}>When CORE-SW1 stops answering</p>
        <dl>
          <dt>It says</dt>
          <dd>{value.speak ? <Said value={value} /> : <span className={styles.nothing}>Nothing: Speak is off</span>}</dd>
          <dt>It shows</dt>
          <dd>
            {value.system_notification === 'never' ? (
              <span className={styles.nothing}>No system notification</span>
            ) : (
              <>
                <strong>{shown.title}</strong>
                <br />
                {shown.body}
              </>
            )}
          </dd>
        </dl>
      </div>
    </Group>
  );
}

/** A line is said with its sound, and without one not at all. */
function Said({ value }: { value: ScreenForm }) {
  const silent = (sound: ScreenSound) => sound === 'none';
  if (silent(value.sounds.critical) && silent(value.resolved)) {
    return <span className={styles.nothing}>Nothing: a line is said with its sound, and that is None</span>;
  }
  return (
    <>
      {!silent(value.sounds.critical) && <span className={styles.line}>“{spokenLine(EXAMPLE, value, 'firing')}”</span>}
      {!silent(value.resolved) && (
        <span className={styles.line}>“{spokenLine(EXAMPLE, value, 'resolved')}” once it is over</span>
      )}
    </>
  );
}

// -------------------------------------------------------------- quiet hours

function Quiet({ value, change, problem }: Part & { problem?: string }) {
  const id = useId();
  const { quiet } = value;
  const set = (patch: Partial<QuietHours>) => change({ quiet: { ...quiet, ...patch } });
  const overnight = quiet.from !== '' && quiet.to !== '' && quiet.to < quiet.from;
  // Marked where it is wrong, which is also where the focus goes after Save:
  // the empty time, both where it is about the two together, or the days.
  const oneEmpty = (quiet.from === '') !== (quiet.to === '');
  const daysWrong =
    (problem !== undefined && quiet.from !== quiet.to && !oneEmpty && quiet.days.length === 0) || undefined;
  const timeWrong = (time: string) => (problem !== undefined && !daysWrong && !(oneEmpty && time !== '')) || undefined;
  return (
    <Group title="Quiet hours">
      <Checkbox checked={value.quiet_hours} onChange={(event) => change({ quiet_hours: event.target.checked })}>
        Make no sound and say nothing at certain hours
      </Checkbox>
      {value.quiet_hours && (
        <>
          <div className={styles.row}>
            <Field label="From">
              <Input
                aria-label="Quiet from"
                aria-describedby={`${id}-help`}
                type="time"
                invalid={timeWrong(quiet.from)}
                value={quiet.from}
                onChange={(event) => set({ from: event.target.value })}
              />
            </Field>
            <Field label="To">
              <Input
                aria-label="Quiet to"
                aria-describedby={`${id}-help`}
                type="time"
                invalid={timeWrong(quiet.to)}
                value={quiet.to}
                onChange={(event) => set({ to: event.target.value })}
              />
            </Field>
          </div>
          <div role="group" aria-label="Days it starts on" aria-describedby={`${id}-help`} className={styles.days}>
            {WEEKDAYS.map((day) => (
              <Checkbox
                key={day}
                aria-label={weekdayLabel(day)}
                aria-invalid={daysWrong}
                checked={quiet.days.includes(day)}
                onChange={(event) =>
                  set({ days: WEEKDAYS.filter((other) => (other === day ? event.target.checked : quiet.days.includes(other))) })
                }
              >
                {weekdayLabel(day).slice(0, 3)}
              </Checkbox>
            ))}
          </div>
          <p id={`${id}-help`} className={problem ? styles.error : styles.hint} role={problem ? 'alert' : undefined}>
            {problem ??
              `Each screen goes by its own clock. ${
                overnight
                  ? `It ends the next morning: ticked on Friday, it is quiet until ${quiet.to} on Saturday.`
                  : 'The days are those it starts on.'
              } Alerts are still shown.`}
          </p>
          <Checkbox
            checked={quiet.keep === 'critical'}
            onChange={(event) => set({ keep: event.target.checked ? 'critical' : 'none' })}
          >
            Critical alerts sound and speak all the same
          </Checkbox>
          {quiet.keep === 'none' && (
            <p className={styles.hint} data-tone="warn">
              Without it a critical alert makes no sound on any screen at these hours.
            </p>
          )}
        </>
      )}
    </Group>
  );
}
