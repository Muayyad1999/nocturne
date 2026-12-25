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

/** A `Notification` that records what was shown. */
function fakeNotifications() {
  const shown: { title: string; body?: string; tag?: string; requireInteraction?: boolean }[] = [];
  class FakeNotification {
    static permission: NotificationPermission = 'granted';
    onclick: (() => void) | null = null;
    constructor(title: string, options: NotificationOptions = {}) {
      shown.push({ title, body: options.body, tag: options.tag, requireInteraction: options.requireInteraction });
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
    desktop.firing(firing(), channel({ system_notification: 'always' }), { browser_notifications: true });
    desktop.test(channel({ system_notification: 'always' }), { browser_notifications: true });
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
    expect(fake.shown).toEqual([{ title: 'Critical alert', body: 'Device down', tag: alert.id, requireInteraction: true }]);
    // Announced again (a notice held back by a window, paid later): still one.
    for (const screen of [playing, other]) screen.announce(alert);
    await vi.advanceTimersByTimeAsync(0);
    expect(fake.shown).toHaveLength(1);

    // A click brings the window forward and opens the alert.
    fake.instances[0]?.onclick?.();
    expect(opened).toEqual([alert.id]);

    // `away`, with the window in front: the strip is enough.
    const inFront = createBrowserNotifier(apis(true));
    inFront.firing(firing({ severity: 'high' }), channel(), { browser_notifications: true });
    expect(fake.shown).toHaveLength(1);
    // `always` shows it in front too; `never` never; no permission, nothing.
    inFront.firing(firing({ severity: 'high' }), channel({ system_notification: 'always' }), { browser_notifications: true });
    expect(fake.shown.at(-1)).toMatchObject({ title: 'High alert', requireInteraction: false });
    const count = fake.shown.length;
    inFront.firing(firing(), channel({ system_notification: 'never' }), { browser_notifications: true });
    createBrowserNotifier(apis(false)).firing(firing(), channel(), { browser_notifications: false });
    createBrowserNotifier({ ...apis(false), secure: () => false }).firing(firing(), channel(), { browser_notifications: true });
    expect(fake.shown).toHaveLength(count);
  });
});
