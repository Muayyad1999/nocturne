/**
 * Which alerts are this screen's to ring, and with what: the decisions, and
 * the same decisions seen through a running screen (what it schedules and
 * what its strip shows).
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AlertsChangedEvent, ScreenSettings } from '@/api/types/monitor';
import {
  channelFor,
  decideNotice,
  decideTest,
  LISTS_EVERY_ALERT,
  ringingChannel,
  screenChannels,
  soundFor,
  testSound,
  type ScreenContext,
} from './decide';
import { DEFAULT_SCREEN, firing, screenChannel, screenHarness, T0 } from './harness.fixture';

function context(patch: Partial<ScreenContext> = {}): ScreenContext {
  return {
    channels: screenChannels([
      screenChannel('builtin.screens'),
      screenChannel('night', { name: 'Night shift' }, { sounds: { critical: 'chime', high: 'chime', medium: 'chime', low: 'chime', info: 'chime' } }),
      screenChannel('wall', { name: 'NOC wall', enabled: false }),
    ]),
    listen: 'all',
    desktop: false,
    lists: LISTS_EVERY_ALERT,
    ...patch,
  };
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(T0);
});

afterEach(() => {
  vi.useRealTimers();
});

describe('deciding', () => {
  it('plays nothing for a change the engine did not announce', async () => {
    const alert = firing({ screens: ['builtin.screens'] });
    // Counted, snoozed, acknowledged, or a notice held back: no `notification`.
    expect(decideNotice({ alert, notification: null }, context()).kind).toBe('nothing');
    expect(decideNotice({ alert, notification: 'firing' }, context()).kind).toBe('firing');

    const screen = screenHarness({ desktop: true });
    screen.start();
    await vi.advanceTimersByTimeAsync(0);
    // Not announced before, not announced now: a sighting the engine kept to itself.
    screen.change(firing({ notified_at: null, screens: [] }), null);
    await vi.advanceTimersByTimeAsync(5_000);
    expect(screen.frequencies()).toEqual([]);
    expect(screen.lines()).toEqual([]);
    expect(screen.bells).toEqual([]);
  });

  it('plays and shows nothing for an alert on channels this screen does not listen to', async () => {
    const alert = firing({ screens: ['night'] });
    expect(channelFor(alert, context({ listen: ['builtin.screens'] }))).toBeNull();
    expect(decideNotice({ alert, notification: 'firing' }, context({ listen: ['builtin.screens'] })).kind).toBe('nothing');

    const screen = screenHarness({
      prefs: { listen: ['builtin.screens'] },
      channels: [screenChannel('builtin.screens'), screenChannel('night', { name: 'Night shift' })],
    });
    screen.start();
    screen.click();
    await vi.advanceTimersByTimeAsync(0);
    screen.announce(alert);
    await vi.advanceTimersByTimeAsync(5_000);
    expect(screen.frequencies()).toEqual([]);
    expect(screen.lines()).toEqual([]);
    expect(screen.bells).toEqual([]);

    // The one it listens to rings, and is shown.
    const mine = firing({ screens: ['builtin.screens'] });
    screen.announce(mine);
    expect(screen.lines().map((line) => line.key)).toEqual([mine.id]);
    await vi.advanceTimersByTimeAsync(2_000);
    expect(screen.frequencies().slice(0, 2)).toEqual([960, 770]);
  });

  it('reads nothing but screen channels, and has no sound for a severity a channel does not name', () => {
    const mail = screenChannel('mail', { kind: 'email' });
    const bare = { ...screenChannel('bare'), screen: null };
    expect([...screenChannels([mail, bare, screenChannel('night')]).keys()]).toEqual(['night']);
    expect(screenChannels(undefined).size).toBe(0);
    const { info: _none, ...sounds } = DEFAULT_SCREEN.sounds;
    expect(soundFor({ severity: 'info' }, { ...DEFAULT_SCREEN, sounds: sounds as ScreenSettings['sounds'] })).toBe('none');
  });

  it('is never for an alert that needs nobody any more, or that this screen would not list', () => {
    const alert = firing();
    const acknowledged = { ...alert, state: 'acknowledged' as const, acked_at: T0 };
    expect(ringingChannel(alert, context())?.id).toBe('builtin.screens');
    expect(ringingChannel(acknowledged, context())).toBeNull();
    // Announced, and answered before this screen heard of it.
    expect(decideNotice({ alert: acknowledged, notification: 'firing' }, context()).kind).toBe('nothing');
    const hidden = context({ lists: () => false });
    expect(ringingChannel(alert, hidden)).toBeNull();
    for (const notification of ['firing', 'resolved'] as const) expect(decideNotice({ alert, notification }, hidden).kind).toBe('nothing');
  });

  it('the first listened enabled channel in screens order decides', () => {
    const alert = firing({ screens: ['wall', 'night', 'builtin.screens'] });
    // `wall` is switched off, so `night` — second in the engine's order — is the channel.
    expect(channelFor(alert, context())?.id).toBe('night');
    // Not listening to `night`: the next one.
    expect(channelFor(alert, context({ listen: ['builtin.screens', 'wall'] }))?.id).toBe('builtin.screens');
    // An id the screen does not know (a channel deleted since) is skipped.
    expect(channelFor(firing({ screens: ['gone', 'builtin.screens'] }), context())?.id).toBe('builtin.screens');
    const event: AlertsChangedEvent = { alert, notification: 'firing' };
    const decision = decideNotice(event, context());
    expect(decision.kind === 'firing' && decision.sound).toBe('chime');
  });

  it('in the desktop every screen channel is listened to', () => {
    const alert = firing({ screens: ['night'] });
    const browser = context({ listen: ['builtin.screens'] });
    expect(channelFor(alert, browser)).toBeNull();
    // The desktop cannot hold a choice the shell, which reads only the engine, would not know.
    expect(channelFor(alert, { ...browser, desktop: true })?.id).toBe('night');
    // A channel switched off is off in the desktop too.
    expect(channelFor(firing({ screens: ['wall'] }), { ...browser, desktop: true })).toBeNull();
  });

  it('a test plays on a listening screen even when its channel is off', async () => {
    expect(decideTest({ channel_id: 'wall', name: 'NOC wall' }, context())?.id).toBe('wall');
    expect(decideTest({ channel_id: 'wall', name: 'NOC wall' }, context({ listen: ['night'] }))).toBeNull();
    expect(testSound(screenChannel('x').screen!)).toBe('siren');
    // The loudest it has, which need not be the worst severity's; one it does not name has none.
    expect(testSound({ ...DEFAULT_SCREEN, sounds: { critical: 'none', medium: 'double', low: 'chime' } as ScreenSettings['sounds'] })).toBe('double');
    expect(testSound({ ...DEFAULT_SCREEN, sounds: { critical: 'none', high: 'none', medium: 'none', low: 'none', info: 'none' } })).toBe('none');

    const screen = screenHarness({ desktop: true, channels: [screenChannel('wall', { name: 'NOC wall', enabled: false })] });
    screen.start();
    await vi.advanceTimersByTimeAsync(0);
    screen.emit('notify.screen_tested', { channel_id: 'wall', name: 'NOC wall' });
    expect(screen.lines()[0]).toMatchObject({ kind: 'test', status: 'Test of NOC wall — no device is in trouble' });
    await vi.advanceTimersByTimeAsync(2_000);
    expect(screen.frequencies().slice(0, 2)).toEqual([960, 770]);
    // It takes the line for ten seconds, then gives it back.
    await vi.advanceTimersByTimeAsync(10_000);
    expect(screen.lines()).toEqual([]);
  });

  it("plays the channel sound for the alert's current severity", async () => {
    const screen = screenHarness({ desktop: true });
    screen.start();
    await vi.advanceTimersByTimeAsync(0);
    const alert = firing({ severity: 'high' });
    screen.announce(alert);
    await vi.advanceTimersByTimeAsync(2_000);
    expect(screen.frequencies()).toEqual([880, 880, 880]);

    // A later sighting raised it to critical: the next slot is the siren,
    // and it now repeats, as critical alerts do on this channel. Who hears
    // it — `screens` — does not change.
    screen.change({ ...alert, severity: 'critical', count: 2 }, null);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(screen.frequencies().slice(3, 5)).toEqual([960, 770]);
  });
});
