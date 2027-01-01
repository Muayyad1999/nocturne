/**
 * System notifications in a browser: from the tab that plays, one per alert,
 * in the channel's words — and in the desktop application, never touched.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useConnection } from '@/api/connection';
import type { Alert } from '@/api/types/monitor';
import { createBrowserNotifier, GAP_MS, pageNotifier, type NotifyApis } from './browserNotify';
import { screenChannels, type ScreenChannel } from './decide';
import { createElection } from './election';
import { fakeLocks, fakeStorage } from './fakes.fixture';
import { firing, screenChannel, screenHarness, T0 } from './harness.fixture';
import { askForBrowserNotifications } from './thisScreen';

/** A `Notification` whose notifications stay up until they are closed, one for each tag, as the system's do. */
function fakeNotifications() {
  const shown: (NotificationOptions & { title: string; onclick: (() => void) | null; close: () => void })[] = [];
  class FakeNotification {
    static permission: NotificationPermission = 'granted';
    onclick: (() => void) | null = null;
    onclose: (() => void) | null = null;
    constructor(
      readonly title: string,
      options: NotificationOptions,
    ) {
      Object.assign(this, options);
      const same = shown.findIndex((other) => other.tag === options.tag);
      const [replaced] = shown.splice(same < 0 ? shown.length : same, 1, this);
      (replaced as FakeNotification | undefined)?.onclose?.();
    }
    close() {
      const at = shown.indexOf(this);
      if (at < 0) return;
      shown.splice(at, 1);
      this.onclose?.();
    }
  }
  return { shown, Notification: FakeNotification as unknown as typeof Notification };
}

/** A browser that lets the page notify, with the window away unless `patch` says otherwise. */
function browser(fake: ReturnType<typeof fakeNotifications>, patch: Partial<NotifyApis> = {}): NotifyApis {
  return { Notification: () => fake.Notification, secure: () => true, hidden: () => true, focused: () => false, open: () => {}, ...patch };
}

const ASKED = { browser_notifications: true };

function channel(patch: Partial<ScreenChannel['screen']> = {}): ScreenChannel {
  return screenChannels([screenChannel('builtin.screens', {}, patch)]).get('builtin.screens')!;
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(T0);
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  useConnection.setState({ transport: null });
});

describe('browser notifications', () => {
  it('the desktop page never touches Notification', async () => {
    // The desktop's WebView puts a stand-in here whose commands the page may not use.
    const touched: string[] = [];
    const standIn = new Proxy(function () {}, {
      get: (_, property) => void touched.push(String(property)),
      construct: () => {
        touched.push('new');
        return {};
      },
    });
    vi.stubGlobal('Notification', standIn);
    vi.stubGlobal('isSecureContext', true);

    expect(pageNotifier(true, () => {})).toBeNull();
    useConnection.setState({ transport: 'tauri' });
    await expect(askForBrowserNotifications()).resolves.toBe('unavailable');
    expect(touched).toEqual([]);
  });

  it('one browser notification per alert tagged with its id from the tab that plays', async () => {
    const fake = fakeNotifications();
    const opened: (string | null)[] = [];
    const locks = fakeLocks();
    const storage = fakeStorage();
    const tab = (id: string) =>
      screenHarness({
        storage,
        prefs: ASKED,
        notifier: createBrowserNotifier(browser(fake, { open: (alertId) => void opened.push(`${id}: ${alertId}`) })),
        election: createElection({ desktop: false, locks: locks.manager, BroadcastChannel: undefined, id, now: () => Date.now() }),
      });
    const playing = tab('playing');
    const other = tab('other');
    playing.start();
    other.start();
    // Nobody has clicked in either, so neither can play: each shows it, and the system keeps one for the alert.
    const early = firing();
    for (const screen of [other, playing]) screen.announce(early);
    await vi.advanceTimersByTimeAsync(0);
    expect(fake.shown.map(({ tag }) => tag)).toEqual([early.id]);
    fake.shown.length = 0;
    for (const screen of [playing, other, playing]) {
      screen.click();
      await vi.advanceTimersByTimeAsync(0);
    }
    expect(playing.election.isSpeaker()).toBe(true);

    const alert = firing({ severity: 'critical', device: 'CORE-SW1' });
    for (const screen of [other, playing]) screen.announce(alert);
    await vi.advanceTimersByTimeAsync(0);
    expect(fake.shown).toMatchObject([{ title: 'Critical alert', body: 'Device down', tag: alert.id, requireInteraction: true, silent: null }]);

    // A click brings the window forward, opens the alert and takes the notification away.
    fake.shown[0]?.onclick?.();
    expect(opened).toEqual([`playing: ${alert.id}`]);
    expect(fake.shown).toEqual([]);
  });

  it('comes when the window is away, or always, or never, as the channel says, and only where this screen asked for it', () => {
    const fake = fakeNotifications();
    const inFront = { hidden: () => false, focused: () => true };
    const shows = (apis: Partial<NotifyApis>, setting: 'away' | 'always' | 'never', prefs = ASKED) => {
      fake.shown.length = 0;
      createBrowserNotifier(browser(fake, apis)).firing(firing({ severity: 'high' }), channel({ system_notification: setting }), prefs, false);
      return fake.shown.length === 1;
    };
    // With the window in front the strip is enough.
    expect([shows({}, 'away'), shows(inFront, 'away'), shows(inFront, 'always'), shows({}, 'never')]).toEqual([true, false, true, false]);
    // Away is also another program in front of it, and a locked screen.
    expect(shows({ hidden: () => false }, 'away')).toBe(true);
    expect(shows({ focused: () => true }, 'away')).toBe(true);
    expect(shows({}, 'always', { browser_notifications: false })).toBe(false);
    // Plain HTTP on a network.
    expect(shows({ secure: () => false }, 'always')).toBe(false);
    expect(shows({}, 'always')).toBe(true);
    expect(fake.shown).toMatchObject([{ title: 'High alert', requireInteraction: false }]);
  });

  it('an alert announced once more comes up again, instead of changing silently the one still on the screen', () => {
    const fake = fakeNotifications();
    const notifier = createBrowserNotifier(browser(fake));
    const alert = firing();
    notifier.firing(alert, channel(), ASKED, false);
    const closed = vi.spyOn(fake.shown[0]!, 'close');
    vi.advanceTimersByTime(GAP_MS + 1);
    notifier.firing({ ...alert, notified_at: Date.now() }, channel(), ASKED, false);
    expect(closed).toHaveBeenCalledOnce();
    expect(fake.shown).toHaveLength(1);
    notifier.over(alert.id);
    expect(fake.shown).toEqual([]);
  });

  it('a site that loses its uplink is three notifications and a count, not one for each of its four hundred alerts', async () => {
    const fake = fakeNotifications();
    const opened: (string | null)[] = [];
    let hidden = true;
    const notifier = createBrowserNotifier(browser(fake, { hidden: () => hidden, focused: () => !hidden, open: (id) => void opened.push(id) }));
    const shownNow = () => fake.shown.map(({ title, body }) => `${title}: ${body}`);
    const high = (silent = false, setting: 'away' | 'always' = 'away') =>
      notifier.firing(firing({ severity: 'high' }), channel({ system_notification: setting }), ASKED, silent);
    for (let index = 0; index < 400; index += 1) high();
    expect(shownNow()).toEqual(Array(3).fill('High alert: Device down'));
    // What is worse than all of them is told by itself, and at once.
    notifier.firing(firing({ severity: 'critical' }), channel(), ASKED, false);
    notifier.firing(firing({ severity: 'critical' }), channel(), ASKED, false);
    expect(shownNow()).toHaveLength(4);
    expect(fake.shown[3]).toMatchObject({ title: 'Critical alert', requireInteraction: true });
    await vi.advanceTimersByTimeAsync(GAP_MS);
    expect(shownNow().slice(4)).toEqual(['Nocturne: 398 more alerts need attention']);
    // One of those it stands for is critical, so it stays up like one.
    expect(fake.shown[4]).toMatchObject({ requireInteraction: true, silent: null });
    // It goes on: the count grows in its place, and nothing else comes.
    high();
    await vi.advanceTimersByTimeAsync(GAP_MS);
    expect(shownNow().slice(4)).toEqual(['Nocturne: 399 more alerts need attention']);
    fake.shown[4]?.onclick?.();
    expect(opened).toEqual([null]);

    // Ten seconds without another, and each is told by itself again.
    await vi.advanceTimersByTimeAsync(GAP_MS);
    fake.shown.length = 0;
    for (let index = 0; index < 4; index += 1) high(true);
    await vi.advanceTimersByTimeAsync(GAP_MS);
    expect(shownNow()).toEqual([...Array(3).fill('High alert: Device down'), 'Nocturne: 1 more alert needs attention']);
    // Muted here, or quiet hours: the count makes no sound of the system's own either.
    expect(fake.shown[3]).toMatchObject({ requireInteraction: false, silent: true });

    // Whoever is back at the window sees the strip, and needs no count — unless the channel always notifies.
    await vi.advanceTimersByTimeAsync(GAP_MS);
    for (const [setting, count] of [['away', 3], ['always', 4]] as const) {
      fake.shown.length = 0;
      hidden = true;
      for (let index = 0; index < 4; index += 1) high(false, setting);
      hidden = false;
      await vi.advanceTimersByTimeAsync(2 * GAP_MS);
      expect(shownNow()).toHaveLength(count);
    }
  });

  it('one closes once its alert is acknowledged or over, and the count once all it counted are', async () => {
    const fake = fakeNotifications();
    const notifier = createBrowserNotifier(browser(fake));
    const alerts = Array.from({ length: 6 }, () => firing({ severity: 'critical' }));
    const [first, second, , fourth, fifth, sixth] = alerts as [Alert, Alert, Alert, Alert, Alert, Alert];
    for (const alert of alerts) notifier.firing(alert, channel(), ASKED, false);
    notifier.over(first.id);
    // Answered before it was ever counted on the screen.
    notifier.over(fourth.id);
    expect(fake.shown.map(({ tag }) => tag)).toEqual(alerts.slice(1, 3).map(({ id }) => id));
    await vi.advanceTimersByTimeAsync(GAP_MS);
    expect(fake.shown.at(-1)?.body).toBe('2 more alerts need attention');
    // Long after the storm the number still goes down, without a sound of the system's own.
    await vi.advanceTimersByTimeAsync(5 * GAP_MS);
    notifier.over(fifth.id);
    await vi.advanceTimersByTimeAsync(GAP_MS);
    expect(fake.shown.at(-1)).toMatchObject({ body: '1 more alert needs attention', silent: true, requireInteraction: true, tag: 'more' });
    notifier.over(sixth.id);
    expect(fake.shown.map(({ tag }) => tag)).toEqual(alerts.slice(1, 3).map(({ id }) => id));
    // Closed by a person; that it is over as well changes nothing, and neither does one never shown.
    fake.shown[0]?.close();
    notifier.over(second.id);
    notifier.over('nobody heard of it');
    expect(fake.shown).toHaveLength(1);
    notifier.dispose();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('a count that somebody closed does not come back with a smaller number', async () => {
    const fake = fakeNotifications();
    const notifier = createBrowserNotifier(browser(fake));
    const alerts = Array.from({ length: 6 }, () => firing({ severity: 'high' }));
    for (const alert of alerts) notifier.firing(alert, channel(), ASKED, false);
    await vi.advanceTimersByTimeAsync(GAP_MS);
    notifier.over(alerts[3]!.id);
    fake.shown.at(-1)?.close();
    notifier.over(alerts[4]!.id);
    await vi.advanceTimersByTimeAsync(5 * GAP_MS);
    expect(fake.shown.map(({ tag }) => tag)).toEqual(alerts.slice(0, 3).map(({ id }) => id));
  });

  it('what was to be counted and is answered before the count comes is not shown as a count of none', async () => {
    const fake = fakeNotifications();
    const notifier = createBrowserNotifier(browser(fake));
    const alerts = Array.from({ length: 5 }, () => firing({ severity: 'high' }));
    for (const alert of alerts) notifier.firing(alert, channel(), ASKED, false);
    for (const { id } of alerts.slice(3)) notifier.over(id);
    await vi.advanceTimersByTimeAsync(3 * GAP_MS);
    expect(fake.shown.map(({ tag }) => tag)).toEqual(alerts.slice(0, 3).map(({ id }) => id));
  });

  it('on a screen: an acknowledgement, an end, and one this screen only finds in the list all close it; a snooze does not', async () => {
    const fake = fakeNotifications();
    const screen = screenHarness({ notifier: createBrowserNotifier(browser(fake)), prefs: ASKED });
    screen.start();
    await vi.advanceTimersByTimeAsync(0);
    const shown = async () => {
      await vi.advanceTimersByTimeAsync(0);
      return fake.shown.map(({ tag }) => tag);
    };
    const [acked, over, missed] = [firing(), firing(), firing()];
    for (const alert of [acked, over, missed]) screen.announce(alert);
    expect(await shown()).toHaveLength(3);
    screen.change({ ...acked, snoozed_until: Date.now() + 60_000 });
    expect(await shown()).toHaveLength(3);
    screen.change({ ...acked, state: 'acknowledged', acked_at: Date.now() });
    expect(await shown()).toEqual([over.id, missed.id]);
    screen.change({ ...over, state: 'resolved', resolved_at: Date.now() }, 'resolved');
    expect(await shown()).toEqual([missed.id]);
    screen.setList([]);
    screen.reconnect();
    expect(await shown()).toEqual([]);

    // Answered while this tab was asking whether another one shows it. The
    // gap has passed, so each is shown by itself and not counted.
    await vi.advanceTimersByTimeAsync(2 * GAP_MS);
    vi.spyOn(screen.election, 'isSpeaker').mockReturnValue(false);
    vi.spyOn(screen.election, 'speakerExists').mockResolvedValue(false);
    const [quick, waits] = [firing(), firing()];
    screen.announce(quick);
    screen.runtime.acknowledged(quick.id);
    screen.announce(waits);
    expect(await shown()).toEqual([waits.id]);
    screen.runtime.dispose();
  });

  it('a refused, withdrawn or impossible permission shows nothing and breaks nothing', () => {
    const shown: string[] = [];
    const notifier = (Api: unknown) => createBrowserNotifier(browser(fakeNotifications(), { Notification: () => Api as typeof Notification }));
    class Denied {
      static permission = 'denied';
      constructor(title: string) {
        shown.push(title);
      }
    }
    /** Chrome on Android has the constructor and allows it only to a service worker. */
    class WorkersOnly {
      static permission = 'granted';
      constructor() {
        throw new TypeError("Failed to construct 'Notification': Illegal constructor.");
      }
    }
    for (const Api of [undefined, Denied, WorkersOnly]) {
      notifier(Api).firing(firing(), channel(), ASKED, false);
      notifier(Api).test(channel(), ASKED, false);
    }
    expect(shown).toEqual([]);
  });

  it("goes on while this screen is muted or the channel quiet, without the operating system's own sound", async () => {
    const fake = fakeNotifications();
    const notifier = () => createBrowserNotifier(browser(fake));
    const muted = screenHarness({ notifier: notifier(), prefs: { ...ASKED, muted_until: 'manual' } });
    muted.start();
    await vi.advanceTimersByTimeAsync(0);
    muted.announce(firing());
    expect(fake.shown).toMatchObject([{ title: 'Critical alert', silent: true }]);
    // Before the first click nothing can be heard from the page: the system's sound is welcome.
    const waiting = screenHarness({ notifier: notifier(), prefs: ASKED });
    waiting.start();
    await vi.advanceTimersByTimeAsync(0);
    waiting.announce(firing({ severity: 'high' }));
    expect(fake.shown.at(-1)).toMatchObject({ title: 'High alert', silent: null });
  });

  it('muted, switched off or closed in the middle of a storm, its count makes no sound, or does not come', async () => {
    const countAfter = async (change: (screen: ReturnType<typeof screenHarness>) => void) => {
      const fake = fakeNotifications();
      const screen = screenHarness({ notifier: createBrowserNotifier(browser(fake)), prefs: ASKED });
      screen.start();
      await vi.advanceTimersByTimeAsync(0);
      for (let index = 0; index < 5; index += 1) screen.announce(firing({ severity: 'high' }));
      expect(fake.shown).toHaveLength(3);
      change(screen);
      await vi.advanceTimersByTimeAsync(GAP_MS);
      return fake.shown.slice(3).map(({ body, silent }) => [body, silent]);
    };
    expect(await countAfter(() => {})).toEqual([['2 more alerts need attention', null]]);
    expect(await countAfter((screen) => screen.setPrefs({ muted_until: 'manual' }))).toEqual([['2 more alerts need attention', true]]);
    expect(await countAfter((screen) => screen.setPrefs({ browser_notifications: false }))).toEqual([]);
    expect(await countAfter((screen) => screen.runtime.dispose())).toEqual([]);
  });

  it('a test of the channel is shown once, as a test, with the window in front too', async () => {
    const fake = fakeNotifications();
    const notifier = createBrowserNotifier(browser(fake, { hidden: () => false, focused: () => true }));
    const screen = screenHarness({ notifier, prefs: ASKED });
    screen.start();
    await vi.advanceTimersByTimeAsync(0);
    screen.emit('notify.screen_tested', { channel_id: 'builtin.screens', name: 'Nocturne screens' });
    expect(fake.shown).toMatchObject([
      { title: 'Nocturne test notification', body: 'A test of the screen channel Nocturne screens. No device is in trouble.', tag: 'test:builtin.screens' },
    ]);
    expect(fake.shown[0]?.silent).toBeNull();
    // Muted here, the system adds no sound of its own to a test either.
    screen.setPrefs({ muted_until: 'manual' });
    screen.emit('notify.screen_tested', { channel_id: 'builtin.screens', name: 'Nocturne screens' });
    expect(fake.shown).toMatchObject([{ silent: true }]);
    // A channel that never shows one shows none for its test either.
    fake.shown.length = 0;
    notifier.test(channel({ system_notification: 'never' }), ASKED, false);
    expect(fake.shown).toEqual([]);
  });
});
