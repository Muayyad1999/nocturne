/**
 * System notifications in a browser: from the tab that plays, one per alert,
 * in the channel's words — and in the desktop application, never touched.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useConnection } from '@/api/connection';
import { createBrowserNotifier, pageNotifier, type NotifyApis } from './browserNotify';
import { screenChannels, type ScreenChannel } from './decide';
import { createElection } from './election';
import { fakeLocks, fakeStorage } from './fakes.fixture';
import { firing, screenChannel, screenHarness, T0 } from './harness.fixture';
import { askForBrowserNotifications } from './thisScreen';

/** A `Notification` whose notifications stay up until they are closed, one for each tag, as the system's do. */
function fakeNotifications() {
  const shown: (NotificationOptions & { title: string; onclick: (() => void) | null })[] = [];
  class FakeNotification {
    static permission: NotificationPermission = 'granted';
    onclick: (() => void) | null = null;
    constructor(
      readonly title: string,
      options: NotificationOptions,
    ) {
      Object.assign(this, options);
      const same = shown.findIndex((other) => other.tag === options.tag);
      shown.splice(same < 0 ? shown.length : same, 1, this);
    }
    close() {
      shown.splice(shown.indexOf(this), 1);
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
