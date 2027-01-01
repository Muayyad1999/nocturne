import { describe, expect, test } from 'vitest';
import { RpcError } from '@/api/errors';
import type { EmailSettings } from '@/api/types/monitor';
import type { ScreenSettings } from '@/api/types/monitor';
import { channelProblems, channelSaveParams, refusalField, screenForm, type ChannelForm, type ScreenForm } from './channelForm';

const email: EmailSettings = {
  host: 'smtp.example.net',
  port: 587,
  starttls: 'auto',
  username: 'noc',
  from: 'nocturne@example.net',
  to: ['noc@example.net'],
};

function form(patch: Partial<ChannelForm> = {}): ChannelForm {
  return {
    name: ' Night shift ',
    kind: 'webhook',
    enabled: true,
    min_severity: 'info',
    email,
    secret: undefined,
    own_network: false,
    screen: screenForm(null),
    ...patch,
  };
}

/** A screen channel's form, as `stored` opens it and then changed. */
function screenChannel(patch: Partial<ScreenForm> = {}, stored: ScreenSettings | null = null): ChannelForm {
  return form({ kind: 'screen', min_severity: 'high', screen: { ...screenForm(stored), ...patch } });
}

const QUIET = { from: '22:00', to: '07:00', days: ['mon', 'fri'], keep: 'none' } as const;

describe('what the channel form sends', () => {
  test('a webhook says whether its receiver is on your own network, and sends its URL only when typed', () => {
    expect(channelSaveParams(form({ own_network: true }))).toEqual({
      name: 'Night shift',
      kind: 'webhook',
      enabled: true,
      min_severity: 'info',
      own_network: true,
    });
    expect(channelSaveParams(form({ id: 'c1', secret: 'http://10.0.0.5/hook' }))).toMatchObject({
      id: 'c1',
      url: 'http://10.0.0.5/hook',
      own_network: false,
    });
    // An empty string is "clear it", which the backend refuses for a webhook
    // and says so beside the field.
    expect(channelSaveParams(form({ secret: '' }))).toMatchObject({ url: '' });
  });

  test('an e-mail channel sends its settings and password, and never the own-network mark', () => {
    // Ticked on a webhook and then switched to e-mail: the mark is about a
    // webhook's receiver, and the backend refuses it on e-mail.
    const params = channelSaveParams(form({ kind: 'email', secret: 'hunter2', own_network: true }));
    expect(params).toEqual({
      name: 'Night shift',
      kind: 'email',
      enabled: true,
      min_severity: 'info',
      email,
      password: 'hunter2',
    });
    expect('own_network' in params).toBe(false);
    expect('url' in params).toBe(false);
  });
});

describe('what a screen channel sends', () => {
  test('a screen channel sends its settings and never a secret', () => {
    // A URL typed, and a box ticked, before the kind was changed to Screens.
    const params = channelSaveParams({ ...screenChannel(), secret: 'https://hooks.example.net/T0/B0', own_network: true });
    expect(params).toEqual({
      name: 'Night shift',
      kind: 'screen',
      enabled: true,
      min_severity: 'high',
      // What the engine gives a new one: the form and the engine must not
      // start from two different ideas of it.
      screen: {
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
      },
    });
  });

  test('what was stored comes back as it was when nothing is touched', () => {
    const stored: ScreenSettings = {
      sounds: { critical: 'alarm', high: 'none', medium: 'chime', low: 'double', info: 'siren' },
      resolved: 'none',
      repeat_every_s: 300,
      repeat_max: 3,
      repeat_min_severity: 'medium',
      speak: true,
      include_device: true,
      include_title: true,
      system_notification: 'never',
      quiet: { ...QUIET, days: [...QUIET.days] },
    };
    expect(channelSaveParams(screenChannel({}, stored)).screen).toEqual(stored);
    const never = { ...stored, repeat_every_s: 0, quiet: null };
    expect(channelSaveParams(screenChannel({}, never)).screen).toEqual(never);
  });

  test('numbers are sent as numbers, and days in the order of the week', () => {
    const { screen } = channelSaveParams(
      screenChannel({ repeat_every_s: ' 90 ', repeat_max: '4', quiet_hours: true, quiet: { ...QUIET, days: ['sun', 'fri', 'mon'] } }),
    );
    expect(screen).toMatchObject({ repeat_every_s: 90, repeat_max: 4, quiet: { days: ['mon', 'fri', 'sun'] } });
  });

  test('repeats taken away send no interval, and a number left half-typed under them is no obstacle', () => {
    const off = screenChannel({ repeats: false, repeat_every_s: '6', repeat_max: '' });
    expect(channelProblems(off)).toEqual({});
    expect(channelSaveParams(off).screen).toMatchObject({ repeat_every_s: 0, repeat_max: 10 });
  });
});

describe('what the form checks itself', () => {
  // The engine refuses each of these too, but says "invalid" of the whole
  // call where it cannot even read the number, so nobody would know of which.
  test.each(['', '0', '29', '3601', '-60', '60.5', '1e2', '5000000000', 'sixty'])('repeating every “%s” seconds', (typed) => {
    expect(Object.keys(channelProblems(screenChannel({ repeat_every_s: typed })))).toEqual(['repeat_every_s']);
  });
  test.each(['', '0', '101', '-1', '2.5'])('ringing “%s” times', (typed) => {
    expect(Object.keys(channelProblems(screenChannel({ repeat_max: typed })))).toEqual(['repeat_max']);
  });
  test.each(['30', '3600'])('%s seconds is allowed', (typed) => {
    expect(channelProblems(screenChannel({ repeat_every_s: typed, repeat_max: typed === '30' ? '1' : '100' }))).toEqual({});
  });

  test('quiet hours without a time, without a length or without a day', () => {
    const quiet = (patch: Partial<ScreenForm['quiet']>) =>
      channelProblems(screenChannel({ quiet_hours: true, quiet: { ...QUIET, days: [...QUIET.days], ...patch } }));
    expect(quiet({})).toEqual({});
    expect(quiet({ to: '' }).quiet).toBe('Give both a start and an end.');
    expect(quiet({ to: '22:00' }).quiet).toBe('The start and the end have to differ.');
    expect(quiet({ days: [] }).quiet).toBe('Tick at least one day.');
    // Nobody is asked for a day of quiet hours that are off.
    expect(channelProblems(screenChannel({ quiet: { ...QUIET, days: [] } }))).toEqual({});
  });

  test('another kind is not held up by what a screen channel would need', () => {
    expect(channelProblems({ ...screenChannel({ repeat_every_s: 'x' }), kind: 'webhook' })).toEqual({});
  });
});

describe('which field a refusal belongs beside', () => {
  test('a refusal that names a field of the form goes beside it', () => {
    const refusal = new RpcError('invalid', 'the webhook URL is http://, …', { field: 'url' });
    expect(refusalField(refusal)).toBe('url');
    expect(refusalField(new RpcError('invalid', 'STARTTLS…', { field: 'starttls' }))).toBe('starttls');
  });

  test('a refusal about quiet hours or repeats is shown beside them', () => {
    for (const field of ['quiet', 'repeat_every_s', 'repeat_max'] as const) {
      expect(refusalField(new RpcError('invalid', '…', { field }))).toBe(field);
    }
    // No one field stands for the whole of a screen's settings, or for an
    // address the form does not show: said at the top, they are still read.
    for (const field of ['screen', 'email', 'password']) {
      expect(refusalField(new RpcError('invalid', '…', { field }))).toBeNull();
    }
  });

  test('anything else stays at the top of the form, where it is still read', () => {
    expect(refusalField(null)).toBeNull();
    expect(refusalField(new RpcError('invalid', 'no field'))).toBeNull();
    expect(refusalField(new RpcError('invalid', 'odd', { field: 'colour' }))).toBeNull();
    expect(refusalField(new RpcError('invalid', 'odd', 'url'))).toBeNull();
    // Only a refusal of what was typed belongs to a field: an engine that
    // could not save is not the URL's fault.
    expect(refusalField(new RpcError('internal', 'disk full', { field: 'url' }))).toBeNull();
  });
});
