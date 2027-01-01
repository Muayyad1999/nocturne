/**
 * What the notification-channel form sends, what it checks itself, and where
 * a refusal is shown.
 *
 * `notify.channels.save` refuses with `invalid` and names the field the
 * refusal is about in `details.field` (`ChannelSaveRefusal`), so the drawer
 * shows it beside that field rather than above a long form: "the webhook URL
 * is http://…" belongs under the URL, next to the box that answers it.
 *
 * A screen channel's numbers and times are checked here first, in the
 * engine's words. They are typed as text, and what the engine cannot read as
 * a whole number at all — -1, 60.5, five thousand million — it refuses
 * without saying which field it was.
 */

import { isRpcError } from '@/api/errors';
import type {
  ChannelField,
  ChannelKind,
  ChannelSaveParams,
  EmailSettings,
  QuietHours,
  ScreenSettings,
  Severity,
} from '@/api/types/monitor';
import { WEEKDAYS } from './vocab';

/** The fields a refusal can name, as the backend spells them. */
const FIELDS: readonly ChannelField[] = [
  'name',
  'kind',
  'url',
  'own_network',
  'host',
  'from',
  'to',
  'starttls',
  'repeat_every_s',
  'repeat_max',
  'quiet',
];

/** The drawer's state, as typed. */
export interface ChannelForm {
  id?: string;
  name: string;
  kind: ChannelKind;
  enabled: boolean;
  min_severity: Severity;
  /** Kept while the kind is not e-mail, so switching back loses nothing. */
  email: EmailSettings;
  /** `undefined` leaves the stored secret alone; `''` clears it. */
  secret: string | undefined;
  /** Kept while the kind is e-mail, for the same reason. */
  own_network: boolean;
  /** Kept while the kind is another one, for the same reason. */
  screen: ScreenForm;
}

/**
 * A screen channel's settings as the form holds them: numbers as typed, and
 * repeats and quiet hours as a tick beside values that outlive it, so that
 * taking the tick away and putting it back loses nothing.
 */
export interface ScreenForm extends Omit<ScreenSettings, 'repeat_every_s' | 'repeat_max' | 'quiet'> {
  repeats: boolean;
  repeat_every_s: string;
  repeat_max: string;
  quiet_hours: boolean;
  quiet: QuietHours;
}

/** What the engine gives a new screen channel (`ScreenSettings` in `api/types/monitor.ts`). */
export const NEW_SCREEN: ScreenSettings = {
  sounds: { critical: 'siren', high: 'alarm', medium: 'double', low: 'chime', info: 'none' },
  resolved: 'chime',
  repeat_every_s: 60,
  repeat_max: 10,
  repeat_min_severity: 'critical',
  speak: false,
  include_device: false,
  include_title: false,
  system_notification: 'away',
  quiet: null,
};

/**
 * What quiet hours start as once they are ticked: a night, and one that keeps
 * critical alerts. Whoever wants those silenced too says so.
 */
const NEW_QUIET: QuietHours = { from: '22:00', to: '07:00', days: [...WEEKDAYS], keep: 'critical' };

/** The floor a new channel starts with: the engine's own (a screen makes a sound in a room). */
export function newFloor(kind: ChannelKind): Severity {
  return kind === 'screen' ? 'high' : 'info';
}

export function screenForm(stored: ScreenSettings | null | undefined): ScreenForm {
  const { repeat_every_s, repeat_max, quiet, ...rest } = stored ?? NEW_SCREEN;
  return {
    ...rest,
    repeats: repeat_every_s > 0,
    // Stored as 0 it says "never"; ticked again, it starts where a new channel does.
    repeat_every_s: String(repeat_every_s || NEW_SCREEN.repeat_every_s),
    repeat_max: String(repeat_max),
    quiet_hours: quiet !== null,
    quiet: quiet ?? NEW_QUIET,
  };
}

/** A whole number as typed, or null for anything else. */
function wholeNumber(text: string): number | null {
  return /^\d{1,9}$/.test(text.trim()) ? Number(text) : null;
}

const within = (number: number | null, least: number, most: number): number is number =>
  number !== null && number >= least && number <= most;

/** How the form's repeats read as numbers; null for one that is out of range. */
export function repeatNumbers(form: Pick<ScreenForm, 'repeat_every_s' | 'repeat_max'>): {
  every: number | null;
  max: number | null;
} {
  const every = wholeNumber(form.repeat_every_s);
  const max = wholeNumber(form.repeat_max);
  return { every: within(every, 30, 3_600) ? every : null, max: within(max, 1, 100) ? max : null };
}

export type ChannelProblems = Partial<Record<ChannelField, string>>;

/** What a save of this form would be refused for, in words that say what to type. */
export function channelProblems(form: ChannelForm): ChannelProblems {
  if (form.kind !== 'screen') return {};
  const { repeats, quiet_hours, quiet } = form.screen;
  const problems: ChannelProblems = {};
  if (repeats) {
    const { every, max } = repeatNumbers(form.screen);
    if (every === null) problems.repeat_every_s = 'A whole number of seconds from 30 to 3600 (an hour).';
    if (max === null) problems.repeat_max = 'A whole number from 1 to 100.';
  }
  if (quiet_hours) {
    if (!quiet.from || !quiet.to) problems.quiet = 'Give both a start and an end.';
    else if (quiet.from === quiet.to) problems.quiet = 'The start and the end have to differ.';
    else if (quiet.days.length === 0) problems.quiet = 'Tick at least one day.';
  }
  return problems;
}

function screenSettings(form: ScreenForm): ScreenSettings {
  const { repeats, repeat_every_s: _, repeat_max: __, quiet_hours, quiet, ...rest } = form;
  const { every, max } = repeatNumbers(form);
  return {
    ...rest,
    repeat_every_s: repeats && every !== null ? every : 0,
    // Without repeats nobody is shown this number, so one that was left
    // half-typed must not come back as a refusal of a field that is not there.
    repeat_max: max ?? NEW_SCREEN.repeat_max,
    quiet: quiet_hours ? { ...quiet, days: WEEKDAYS.filter((day) => quiet.days.includes(day)) } : null,
  };
}

/**
 * The parameters for `notify.channels.save`. A URL kind sends the
 * own-network mark; e-mail never does, because the backend refuses it there
 * (an e-mail channel is kept safe by STARTTLS) and a box ticked before the
 * kind was switched must not turn into a refusal nobody can see the reason
 * for. A screen channel sends its settings, and nothing of the other kinds:
 * it has no URL, password, mail server or receiver, and the backend refuses
 * each by name, even empty. The secret is sent only when it was touched.
 */
export function channelSaveParams(form: ChannelForm): ChannelSaveParams {
  const params: ChannelSaveParams = {
    ...(form.id ? { id: form.id } : {}),
    name: form.name.trim(),
    kind: form.kind,
    enabled: form.enabled,
    min_severity: form.min_severity,
  };
  if (form.kind === 'screen') {
    params.screen = screenSettings(form.screen);
    return params;
  }
  const isEmail = form.kind === 'email';
  if (isEmail) params.email = form.email;
  else params.own_network = form.own_network;
  if (form.secret !== undefined) {
    if (isEmail) params.password = form.secret;
    else params.url = form.secret;
  }
  return params;
}

/**
 * The field a refusal of the save is about, or `null` when it is about none
 * the form shows (it is then shown at the top of the form).
 */
export function refusalField(error: unknown): ChannelField | null {
  if (!isRpcError(error) || error.code !== 'invalid') return null;
  const details = error.details;
  if (typeof details !== 'object' || details === null || !('field' in details)) return null;
  const field = (details as { field: unknown }).field;
  return FIELDS.find((known) => known === field) ?? null;
}
