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

interface Shown {
  title: string;
  body?: string;
  tag?: string;
  requireInteraction?: boolean;
  silent: boolean;
}

/** A `Notification` that records what was shown. */
function fakeNotifications() {
  const shown: Shown[] = [];
  class FakeNotification {
    static permission: NotificationPermission = 'granted';
    onclick: (() => void) | null = null;
    constructor(title: string, options: NotificationOptions = {}) {
      shown.push({ title, body: options.body, tag: options.tag, requireInteraction: options.requireInteraction, silent: options.silent === true });
      instances.push(this);
    }
    close() {}
  }
  const instances: FakeNotification[] = [];
  return { shown, instances, Notification: FakeNotification as unknown as typeof Notification };
}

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
    const read = vi.fn(() => globalThis.Notification);
    const desktop = createBrowserNotifier({ desktop: true, Notification: read, secure: () => true, hidden: () => true, focused: () => false, open: () => {} });
    desktop.firing(firing(), channel({ system_notification: 'always' }), { browser_notifications: true }, false);
    desktop.test(channel({ system_notification: 'always' }), { browser_notifications: true }, false);
    expect(read).not.toHaveBeenCalled();

    useConnection.setState({ transport: 'tauri' });
    await expect(askForBrowserNotifications()).resolves.toBe('unavailable');
    expect(touched).toEqual([]);
  });

  it('one browser notification per alert tagged with its id from the tab that plays', async () => {
    const fake = fakeNotifications();
    const opened: (string | null)[] = [];
    const apis = (focused: boolean): NotifyApis => ({
      desktop: false,
      Notification: () => fake.Notification,
      secure: () => true,
      hidden: () => !focused,
      focused: () => focused,
      open: (id) => void opened.push(id),
    });
    const locks = fakeLocks();
    const storage = fakeStorage();
    const tab = (id: string) =>
      screenHarness({
        storage,
        prefs: { browser_notifications: true },
        notifier: createBrowserNotifier(apis(false)),
        election: createElection({ desktop: false, locks: locks.manager, BroadcastChannel: undefined, id, now: () => Date.now() }),
      });
    const playing = tab('playing');
    const other = tab('other');
    playing.start();
    other.start();
    for (const screen of [playing, other, playing]) {
      screen.click();
      await vi.advanceTimersByTimeAsync(0);
    }
    expect(playing.election.isSpeaker()).toBe(true);

    const alert = firing({ severity: 'critical', device: 'CORE-SW1' });
    for (const screen of [playing, other]) screen.announce(alert);
    await vi.advanceTimersByTimeAsync(0);
    expect(fake.shown).toEqual([{ title: 'Critical alert', body: 'Device down', tag: alert.id, requireInteraction: true, silent: false }]);
    // Announced again (a notice held back by a window, paid later): still one.
    for (const screen of [playing, other]) screen.announce(alert);
    await vi.advanceTimersByTimeAsync(0);
    expect(fake.shown).toHaveLength(1);

    // A click brings the window forward and opens the alert.
    fake.instances[0]?.onclick?.();
    expect(opened).toEqual([alert.id]);

    // `away`, with the window in front: the strip is enough.
    const inFront = createBrowserNotifier(apis(true));
    inFront.firing(firing({ severity: 'high' }), channel(), { browser_notifications: true }, false);
    expect(fake.shown).toHaveLength(1);
    // `always` shows it in front too; `never` never; no permission, nothing.
    inFront.firing(firing({ severity: 'high' }), channel({ system_notification: 'always' }), { browser_notifications: true }, false);
    expect(fake.shown.at(-1)).toMatchObject({ title: 'High alert', requireInteraction: false });
    const count = fake.shown.length;
    inFront.firing(firing(), channel({ system_notification: 'never' }), { browser_notifications: true }, false);
    createBrowserNotifier(apis(false)).firing(firing(), channel(), { browser_notifications: false }, false);
    createBrowserNotifier({ ...apis(false), secure: () => false }).firing(firing(), channel(), { browser_notifications: true }, false);
    expect(fake.shown).toHaveLength(count);
  });

  it('a refused, withdrawn or impossible permission shows nothing and breaks nothing', () => {
    const shown: string[] = [];
    const notifier = (Api: unknown) =>
      createBrowserNotifier({
        desktop: false,
        Notification: () => Api as typeof Notification,
        secure: () => true,
        hidden: () => true,
        focused: () => false,
        open: () => {},
      });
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
      notifier(Api).firing(firing(), channel(), { browser_notifications: true }, false);
      notifier(Api).test(channel(), { browser_notifications: true }, false);
    }
    expect(shown).toEqual([]);
  });

  it("goes on while this screen is muted or the channel quiet, without the operating system's own sound", async () => {
    const fake = fakeNotifications();
    const notifier = () =>
      createBrowserNotifier({ desktop: false, Notification: () => fake.Notification, secure: () => true, hidden: () => true, focused: () => false, open: () => {} });
    const prefs = { browser_notifications: true };
    const muted = screenHarness({ notifier: notifier(), prefs: { ...prefs, muted_until: 'manual' } });
    muted.start();
    await vi.advanceTimersByTimeAsync(0);
    muted.announce(firing());
    expect(fake.shown).toMatchObject([{ title: 'Critical alert', silent: true }]);
    // Before the first click nothing can be heard from the page: the system's sound is welcome.
    const waiting = screenHarness({ notifier: notifier(), prefs });
    waiting.start();
    await vi.advanceTimersByTimeAsync(0);
    waiting.announce(firing({ severity: 'high' }));
    expect(fake.shown.at(-1)).toMatchObject({ title: 'High alert', silent: false });
  });

  it('a test of the channel is shown once, as a test, with the window in front too', async () => {
    const fake = fakeNotifications();
    const notifier = createBrowserNotifier({
      desktop: false,
      Notification: () => fake.Notification,
      secure: () => true,
      hidden: () => false,
      focused: () => true,
      open: () => {},
    });
    const screen = screenHarness({ notifier, prefs: { browser_notifications: true } });
    screen.start();
    await vi.advanceTimersByTimeAsync(0);
    screen.emit('notify.screen_tested', { channel_id: 'builtin.screens', name: 'Nocturne screens' });
    expect(fake.shown).toMatchObject([
      { title: 'Nocturne test notification', body: 'A test of the screen channel Nocturne screens. No device is in trouble.', tag: 'test:builtin.screens' },
    ]);
  });
});
