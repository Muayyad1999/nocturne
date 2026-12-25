/**
 * System notifications in a browser (`docs/dev/spec-local-alerts.md`, "What
 * the screen shows"). They come from the tab that plays, only where the
 * channel asks (`away`: the page hidden or the window not focused; `always`),
 * only once this screen has asked for and been granted permission — from a
 * button in its settings, never on load — and only in a secure context. One
 * per alert, tagged with the alert's id so a second tab cannot add another;
 * `requireInteraction` for critical; in the words of `notificationWords`; a
 * click brings the window forward and opens the alert.
 *
 * In the desktop application the page never touches `Notification`: the
 * notification plugin puts a stand-in there whose commands the page is not
 * granted (and whose `permission` reads "granted" on Windows). The shell
 * shows the desktop's notifications itself.
 */

import type { Alert } from '@/api/types/monitor';
import type { ScreenChannel } from './decide';
import { notificationWords, testNotificationWords } from './speech';
import type { ThisScreenPrefs } from './types';

export interface NotifyApis {
  /** Read each time one may be shown: a person gives and takes the permission in the browser's own settings. */
  Notification: () => typeof Notification | undefined;
  /** HTTPS, `localhost` or `127.0.0.1`: plain HTTP on a network gets no notifications. */
  secure: () => boolean;
  hidden: () => boolean;
  focused: () => boolean;
  /** Brings the window forward and opens the alert (Monitoring → Alerts, its drawer). */
  open: (alertId: string | null) => void;
}

type Asked = Pick<ThisScreenPrefs, 'browser_notifications'>;

export interface BrowserNotifier {
  /**
   * `silent` where this screen's mute or the channel's quiet hours hold the
   * alert's sound back: the operating system adds a sound of its own to a
   * notification, and quiet hours that ping are not quiet.
   */
  firing(alert: Alert, channel: ScreenChannel, prefs: Asked, silent: boolean): void;
  test(channel: ScreenChannel, prefs: Asked, silent: boolean): void;
}

/**
 * The page's notifier: none in the desktop — which is decided here, before
 * anything reads `Notification` — and in a browser one over its own APIs.
 */
export function pageNotifier(desktop: boolean, open: (alertId: string | null) => void): BrowserNotifier | null {
  if (desktop) return null;
  return createBrowserNotifier({
    Notification: () => (globalThis as { Notification?: typeof Notification }).Notification,
    secure: () => globalThis.isSecureContext === true,
    hidden: () => document.visibilityState === 'hidden',
    focused: () => document.hasFocus(),
    open,
  });
}

export function createBrowserNotifier(apis: NotifyApis): BrowserNotifier {
  /** Shows one, where this screen has asked for them and the browser lets it. */
  const show = (prefs: Asked, alertId: string | null, words: { title: string; body: string }, silent: boolean, options: NotificationOptions) => {
    if (!prefs.browser_notifications || !apis.secure()) return;
    const NotificationApi = apis.Notification();
    if (NotificationApi?.permission !== 'granted') return;
    try {
      // `silent: null` leaves it to the device's own settings; `false` would be asking for a sound.
      const notification = new NotificationApi(words.title, { body: words.body, silent: silent || null, ...options });
      notification.onclick = () => {
        apis.open(alertId);
        notification.close();
      };
    } catch {
      // A browser that allows notifications only from a service worker
      // (Chrome on Android) refuses the constructor; the strip still shows it.
    }
  };

  return {
    firing(alert, { screen }, prefs, silent) {
      const setting = screen.system_notification;
      if (setting === 'never' || (setting === 'away' && !apis.hidden() && apis.focused())) return;
      show(prefs, alert.id, notificationWords(alert, screen), silent, { tag: alert.id, requireInteraction: alert.severity === 'critical' });
    },
    test(channel, prefs, silent) {
      // Shown with the window in front too: whoever pressed Test is usually looking at it.
      if (channel.screen.system_notification === 'never') return;
      show(prefs, null, testNotificationWords(channel.name), silent, { tag: `test:${channel.id}` });
    },
  };
}
